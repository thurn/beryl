//! Runs the dashboard's action buttons on this machine (see `ignite_core::actions`).
//!
//! The hub hands this machine a run in a heartbeat's reply. The runner fetches the integration
//! branch and looks up the action in its committed `ignite.toml`. It checks out that commit
//! (or fetches and checks out the newest `master` when the action names it) in a worktree the
//! daemon keeps for that action (`actions/<id>/tree` in its home folder) and runs the action's
//! command there, unless that commit's own `ignite.toml` does not list the action with the same
//! command, in which case the run is reported as skipped (see `ActionRunner::not_listed`).
//! That worktree is not a build tree: no ticket leases it, and its build
//! directories survive from one run to the next, so a later run's build is incremental. Each
//! action has a worktree of its own, so two actions at different commits never share files.
//!
//! The command's output goes to `actions/logs/run-<id>.log`. A line that starts with
//! `ignite_core::actions::STEP_PREFIX` starts a step, which is reported to the hub at once. The
//! runner also reports once a minute while the command runs, so the hub can tell a long step
//! from a machine that stopped. When the command ends, the runner reports the outcome and the
//! end of the log.
//!
//! Runs of different actions go on at once. The hub refuses a second run of an action while one
//! is in progress, and the runner refuses one too, with a failed report, should one reach it.
//!
//! An action of the `default` class starts its command at once. One of the `batch` class asks
//! the daemon's scheduler for cores through the same launcher as `ignite run --class batch`, so
//! it does not compete with granted work; while it waits, its step is
//! `ignite_core::actions::WAITING_STEP`. Either way the command is ended, with every process it
//! started, once it has run for `limit_minutes`, and the run is reported as failed. Time spent
//! waiting for cores does not count.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use ignite_core::actions::{
    ACTION_COMMIT_ENV, ACTION_ENV, ACTION_REF_ENV, Action, ActionClass, ActionOrder,
    ActionProgress, ActionRef, Actions, LOG_LIMIT, RunState, WAITING_STEP, step_marker,
};
use ignite_core::config::Config;
use ignite_core::ids::Commit;
use ignite_core::protocol::Class;
use ignite_core::traits::{CommandSpec, Error, Git, Launcher, Result, RunResult};
use ignite_git::{GitCli, worktree};
use ignite_os::proc::Processes;

/// Where the runner sends its reports: the hub, or a test's recorder.
pub trait ActionReports: Send + Sync {
    fn report(&self, progress: &ActionProgress) -> Result<()>;
}

impl ActionReports for crate::hubclient::HubClient {
    fn report(&self, progress: &ActionProgress) -> Result<()> {
        let _: serde_json::Value = self.post("/actions/progress", progress)?;
        Ok(())
    }
}

/// How often the runner reports while a step goes on.
const KEEPALIVE: Duration = Duration::from_mins(1);

/// How often the runner looks for new output and checks the time.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// How many run logs the runner keeps.
const KEPT_LOGS: usize = 20;

/// The start of the local branch each action's worktree is created on, followed by the action's
/// ID. Later runs detach `HEAD` from it.
const BRANCH_PREFIX: &str = "ignite-actions-";

/// Runs actions for this machine.
#[derive(Clone)]
pub struct ActionRunner {
    git: GitCli,
    /// The integration branch, which `ref = "staging"` names.
    staging: String,
    /// The branch of verified commits, which `ref = "master"` names.
    master: String,
    /// The folder that holds the worktrees and the logs.
    dir: PathBuf,
    reports: Arc<dyn ActionReports>,
    /// Starts the commands of `batch` actions with cores from the scheduler.
    launcher: Arc<dyn Launcher>,
    /// The IDs of the actions with a run going on.
    running: Arc<Mutex<HashSet<String>>>,
    /// Held while a run fetches and checks out its commit, so that two runs starting together
    /// do not change the repository's worktree list at once.
    checkouts: Arc<Mutex<()>>,
}

/// An action's place in [`ActionRunner::running`], given up when dropped.
struct Claim {
    running: Arc<Mutex<HashSet<String>>>,
    action: String,
}

impl Drop for Claim {
    fn drop(&mut self) {
        lock(&self.running).remove(&self.action);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl ActionRunner {
    /// A runner for the actions in `config`, keeping its worktrees and logs under `dir`, that
    /// starts `batch` commands with `launcher`.
    pub fn new(
        config: &Config,
        repo: &Path,
        dir: PathBuf,
        reports: Arc<dyn ActionReports>,
        launcher: Arc<dyn Launcher>,
    ) -> ActionRunner {
        ActionRunner {
            git: GitCli {
                repo: repo.to_owned(),
                remote: config.repository.remote.clone(),
            },
            staging: config.repository.staging.clone(),
            master: config.repository.master.clone(),
            dir,
            reports,
            launcher,
            running: Arc::new(Mutex::new(HashSet::new())),
            checkouts: Arc::new(Mutex::new(())),
        }
    }

    /// The worktree that the action with ID `action` runs in.
    pub fn tree(&self, action: &str) -> PathBuf {
        self.dir.join(action).join("tree")
    }

    /// The branch that `reference` names.
    fn branch(&self, reference: ActionRef) -> &str {
        match reference {
            ActionRef::Staging => &self.staging,
            ActionRef::Master => &self.master,
        }
    }

    /// Starts each run in `orders` on a thread of its own, and returns those threads.
    pub fn heard(&self, orders: &[ActionOrder]) -> Vec<std::thread::JoinHandle<()>> {
        let mut started = Vec::new();
        for order in orders {
            if !lock(&self.running).insert(order.action.clone()) {
                self.send(&finished(
                    order.run,
                    RunState::Failed,
                    format!("this machine is already running {}", order.action),
                    String::new(),
                ));
                continue;
            }
            let claim = Claim {
                running: self.running.clone(),
                action: order.action.clone(),
            };
            let runner = self.clone();
            let run = order.run;
            let spawned = std::thread::Builder::new()
                .name(format!("ignite-action-{run}"))
                .spawn(move || {
                    let report = runner.run_order(run, &claim.action);
                    drop(claim);
                    runner.send(&report);
                });
            match spawned {
                Ok(handle) => started.push(handle),
                Err(error) => {
                    // The closure, and the claim in it, were dropped with the failed spawn.
                    self.send(&finished(
                        run,
                        RunState::Failed,
                        format!("could not start a thread: {error}"),
                        String::new(),
                    ));
                }
            }
        }
        started
    }

    /// Reads the integration branch for each order so a newly configured action can run
    /// even when this daemon started before the action was added.
    fn run_order(&self, run: i64, id: &str) -> ActionProgress {
        let (staging, actions) = match self.load_actions() {
            Ok(loaded) => loaded,
            Err(error) => {
                return finished(
                    run,
                    RunState::Failed,
                    format!("could not load actions from {}: {error}", self.staging),
                    String::new(),
                );
            }
        };
        match actions.find(id) {
            Some(action) => self.run(run, action, &staging),
            None => finished(
                run,
                RunState::Failed,
                format!("{}'s ignite.toml has no action {id}", self.staging),
                String::new(),
            ),
        }
    }

    fn load_actions(&self) -> Result<(Commit, Actions)> {
        let commit = self.git.tip(&self.staging)?;
        let text = self
            .git
            .read_file(&commit, "ignite.toml")?
            .ok_or_else(|| Error::NotFound(format!("{commit} has no ignite.toml")))?;
        let config = Config::parse("ignite.toml", &text)
            .map_err(|error| Error::Invalid(error.to_string()))?;
        Ok((commit, config.actions))
    }

    /// Runs `action` as run `run`, and returns the final report.
    fn run(&self, run: i64, action: &Action, staging: &Commit) -> ActionProgress {
        let first = action
            .steps
            .first()
            .cloned()
            .unwrap_or_else(|| "Running".to_owned());
        self.send(&running(run, &first));
        let branch = self.branch(action.reference).to_owned();
        let commit = match self.checkout(action, staging) {
            Ok(commit) => commit,
            Err(error) => {
                return finished(
                    run,
                    RunState::Failed,
                    format!("could not check out {branch}: {error}"),
                    String::new(),
                );
            }
        };
        if let Some(message) = self.not_listed(action, &branch, &commit) {
            return ActionProgress {
                commit: Some(commit),
                ..finished(run, RunState::Skipped, message, String::new())
            };
        }
        let step = match action.class {
            ActionClass::Default => first.clone(),
            ActionClass::Batch => WAITING_STEP.to_owned(),
        };
        self.send(&ActionProgress {
            commit: Some(commit.clone()),
            ..running(run, &step)
        });
        let logs = self.dir.join("logs");
        let file = fs::create_dir_all(&logs)
            .and_then(|()| fs::File::create(logs.join(format!("run-{run}.log"))));
        prune_logs(&logs);
        let mut output = Output {
            file: file.ok(),
            tail: VecDeque::new(),
            bytes: 0,
        };
        let env = vec![
            (ACTION_ENV.to_owned(), action.id.clone()),
            (ACTION_COMMIT_ENV.to_owned(), commit.to_string()),
            (ACTION_REF_ENV.to_owned(), branch),
        ];
        let mut steps = Steps {
            runner: self,
            run,
            step,
            reported: Instant::now(),
        };
        let (state, message) = match action.class {
            ActionClass::Default => self.command(action, &env, &mut steps, &mut output),
            ActionClass::Batch => self.batch(action, env, &first, &mut steps, &mut output),
        };
        finished(run, state, message, output.text())
    }

    /// Why `action` is not run at `commit`, or `None` when it is.
    ///
    /// An action with `ref = "master"` runs at the newest `master`, which can be hours behind
    /// the integration branch. The runner skips the action until the checked-out commit lists
    /// the same command, so it cannot run against code that predates the action.
    fn not_listed(&self, action: &Action, branch: &str, commit: &Commit) -> Option<String> {
        let text =
            fs::read_to_string(self.tree(&action.id).join("ignite.toml")).unwrap_or_default();
        let listed = ignite_core::actions::command_in(&text, &action.id);
        if listed.as_ref() == Some(&action.command) {
            return None;
        }
        let short = commit.to_string();
        let short = &short[..short.len().min(9)];
        Some(match listed {
            None => format!("not run: {branch} at {short} does not list this action yet"),
            Some(_) => {
                format!("not run: {branch} at {short} lists another command for this action")
            }
        })
    }

    /// Checks out the integration commit that supplied the action, or fetches and checks out
    /// the newest verified commit for an action that names `master`.
    fn checkout(&self, action: &Action, staging: &Commit) -> Result<Commit> {
        let tip = match action.reference {
            ActionRef::Staging => staging.clone(),
            ActionRef::Master => self.git.tip(&self.master)?,
        };
        let _held = lock(&self.checkouts);
        let tree = self.tree(&action.id);
        if tree.join(".git").exists() {
            worktree::checkout_detached(&tree, &tip)?;
        } else {
            let parent = tree.parent().unwrap_or(&self.dir);
            fs::create_dir_all(parent).map_err(|e| Error::Io(e.to_string()))?;
            let local = format!("{BRANCH_PREFIX}{}", action.id);
            worktree::add(&self.git.repo, &tree, &local, &tip)?;
        }
        Ok(tip)
    }

    /// Runs a `default` command at once as the leader of a process group, reporting each step
    /// it marks, until it exits or runs out of time.
    fn command(
        &self,
        action: &Action,
        env: &[(String, String)],
        steps: &mut Steps<'_>,
        output: &mut Output,
    ) -> (RunState, String) {
        let mut command = Command::new(&action.command[0]);
        command
            .args(&action.command[1..])
            .current_dir(self.tree(&action.id))
            .envs(env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let native = ignite_os::Native;
        let mut group = match native.spawn_group(&mut command) {
            Ok(group) => group,
            Err(error) => {
                return (
                    RunState::Failed,
                    format!("could not start {}: {error}", action.command[0]),
                );
            }
        };
        let (lines, received) = mpsc::channel();
        let readers: Vec<_> = [
            group
                .child
                .stdout
                .take()
                .map(|out| Box::new(out) as Box<dyn Read + Send>),
            group
                .child
                .stderr
                .take()
                .map(|err| Box::new(err) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        .map(|stream| {
            let lines = lines.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else { break };
                    if lines.send(line).is_err() {
                        break;
                    }
                }
            })
        })
        .collect();
        drop(lines);
        let limit = limit(action);
        let started = Instant::now();
        let mut timed_out = false;
        loop {
            match received.recv_timeout(LOOK_EVERY) {
                Ok(line) => steps.line(line, output),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            steps.keep_alive();
            if started.elapsed() >= limit {
                timed_out = true;
                // The command's whole group: a build tool it started would otherwise run on.
                let _ = native.end_group(&mut group);
                break;
            }
        }
        let status = group.child.wait();
        // A program that left the group may still hold the pipes open; the readers end when it
        // does, so they are not waited for after a timeout.
        if !timed_out {
            for reader in readers {
                let _ = reader.join();
            }
        }
        match status {
            _ if timed_out => (RunState::Failed, stopped(action)),
            Ok(status) if status.success() => (RunState::Succeeded, String::new()),
            Ok(status) => (
                RunState::Failed,
                format!("{} failed: {}", steps.step, exit_text(status.code())),
            ),
            Err(error) => (
                RunState::Failed,
                format!("could not wait for the command: {error}"),
            ),
        }
    }

    /// Runs a `batch` command through the launcher, which waits for the scheduler to grant
    /// cores and then runs it under a supervisor that ends it, with everything it started, at
    /// its hang limit. The output the supervisor writes is read as it grows.
    fn batch(
        &self,
        action: &Action,
        env: Vec<(String, String)>,
        first: &str,
        steps: &mut Steps<'_>,
        output: &mut Output,
    ) -> (RunState, String) {
        // The scheduler holds a command to its share of the machine, so asking for every core
        // means "as many as I may have", as for `ignite run`.
        let cores =
            std::thread::available_parallelism().map_or(1, |n| u32::try_from(n.get()).unwrap_or(1));
        let spec = CommandSpec {
            args: action.command.clone(),
            cwd: self.tree(&action.id),
            env,
            class: Class::Batch,
            cores,
            resources: Vec::new(),
            grows: false,
            tree: None,
            ticket: None,
            // The supervisor counts its hang limit from the command's start, not from the
            // request for cores.
            hang_limit_s: Some(limit(action).as_secs().max(1)),
            reserve: None,
        };
        let (events, heard) = mpsc::channel();
        let launcher = self.launcher.clone();
        let result = std::thread::scope(|scope| {
            let spec = &spec;
            scope.spawn(move || {
                let started = events.clone();
                let report = move |path: &Path| {
                    let _ = started.send(Event::Started(path.to_owned()));
                };
                let result = launcher.run_with_output(spec, &report);
                let _ = events.send(Event::Done(result));
            });
            let mut file: Option<Tail> = None;
            loop {
                match heard.recv_timeout(LOOK_EVERY) {
                    Ok(Event::Started(path)) => {
                        file = Some(Tail::new(path));
                        steps.set(first);
                    }
                    Ok(Event::Done(result)) => break Some((result, file)),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break None,
                }
                if let Some(file) = &mut file {
                    for line in file.lines() {
                        steps.line(line, output);
                    }
                }
                steps.keep_alive();
            }
        });
        let Some((result, file)) = result else {
            return (
                RunState::Failed,
                "the launcher stopped without a result".to_owned(),
            );
        };
        // A launcher that never named the output while the command ran names it now.
        let mut file = file.unwrap_or_else(|| Tail::new(result.output.clone()));
        for line in file.lines().into_iter().chain(file.rest()) {
            steps.line(line, output);
        }
        if result.hung {
            return (RunState::Failed, stopped(action));
        }
        match result.exit {
            Some(0) => (RunState::Succeeded, String::new()),
            code => (
                RunState::Failed,
                format!("{} failed: {}", steps.step, exit_text(code)),
            ),
        }
    }

    fn send(&self, progress: &ActionProgress) {
        if let Err(error) = self.reports.report(progress) {
            eprintln!(
                "ignite: progress of action run {} not sent: {error}",
                progress.run
            );
        }
    }
}

/// What the thread that runs a `batch` command tells the runner.
enum Event {
    /// The command started, writing its output to this file.
    Started(PathBuf),
    Done(RunResult),
}

/// The step a run is in, and when it was last reported.
struct Steps<'a> {
    runner: &'a ActionRunner,
    run: i64,
    step: String,
    reported: Instant,
}

impl Steps<'_> {
    /// Starts `step` and reports it.
    fn set(&mut self, step: &str) {
        step.clone_into(&mut self.step);
        self.reported = Instant::now();
        self.runner.send(&running(self.run, &self.step));
    }

    /// Keeps a line of output, starting the step it marks if it is a step marker.
    fn line(&mut self, line: String, output: &mut Output) {
        if let Some(name) = step_marker(&line) {
            let name = name.to_owned();
            self.set(&name);
        }
        output.push(line);
    }

    /// Reports the step again when a minute has passed since the last report.
    fn keep_alive(&mut self) {
        if self.reported.elapsed() >= KEEPALIVE {
            self.reported = Instant::now();
            self.runner.send(&running(self.run, &self.step));
        }
    }
}

/// A file another process writes, read a whole line at a time as it grows.
struct Tail {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
}

impl Tail {
    fn new(path: PathBuf) -> Tail {
        Tail {
            path,
            offset: 0,
            partial: Vec::new(),
        }
    }

    /// The whole lines written since the last call.
    fn lines(&mut self) -> Vec<String> {
        let Ok(mut file) = fs::File::open(&self.path) else {
            return Vec::new();
        };
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut bytes = Vec::new();
        let Ok(read) = file.read_to_end(&mut bytes) else {
            return Vec::new();
        };
        self.offset += read as u64;
        self.partial.extend_from_slice(&bytes);
        let Some(end) = self.partial.iter().rposition(|&b| b == b'\n') else {
            return Vec::new();
        };
        let complete: Vec<u8> = self.partial.drain(..=end).collect();
        String::from_utf8_lossy(&complete)
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The last line, when the file does not end with a line break.
    fn rest(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.partial);
        (!rest.is_empty()).then(|| String::from_utf8_lossy(&rest).into_owned())
    }
}

/// How long `action`'s command may run.
fn limit(action: &Action) -> Duration {
    Duration::from_secs_f64(action.limit_minutes * 60.0)
}

/// The message of a run whose command was ended at its limit.
fn stopped(action: &Action) -> String {
    format!("stopped after {} minutes", action.limit_minutes)
}

/// The command's output: written to the run's log file as it comes, and its end kept for the
/// final report.
struct Output {
    file: Option<fs::File>,
    tail: VecDeque<String>,
    bytes: usize,
}

impl Output {
    fn push(&mut self, line: String) {
        if let Some(file) = &mut self.file {
            let _ = writeln!(file, "{line}");
        }
        self.bytes += line.len() + 1;
        self.tail.push_back(line);
        while self.bytes > LOG_LIMIT
            && let Some(old) = self.tail.pop_front()
        {
            self.bytes -= old.len() + 1;
        }
    }

    fn text(&self) -> String {
        let mut text = String::with_capacity(self.bytes);
        for line in &self.tail {
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

fn running(run: i64, step: &str) -> ActionProgress {
    ActionProgress {
        run,
        state: RunState::Running,
        step: Some(step.to_owned()),
        commit: None,
        message: None,
        log: None,
    }
}

fn finished(run: i64, state: RunState, message: String, log: String) -> ActionProgress {
    ActionProgress {
        run,
        state,
        step: None,
        commit: None,
        message: (!message.is_empty()).then_some(message),
        log: Some(log),
    }
}

fn exit_text(code: Option<i32>) -> String {
    code.map_or_else(
        || "ended by a signal".to_owned(),
        |code| format!("exit code {code}"),
    )
}

/// Deletes all but the newest [`KEPT_LOGS`] run logs.
fn prune_logs(logs: &Path) {
    let Ok(entries) = fs::read_dir(logs) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    files.sort();
    let excess = files.len().saturating_sub(KEPT_LOGS);
    for (_, path) in files.into_iter().take(excess) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(all(test, unix))]
#[path = "actions_tests.rs"]
mod tests;
