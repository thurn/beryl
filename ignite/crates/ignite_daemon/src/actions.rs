//! Runs the dashboard's action buttons on this machine (see `ignite_core::actions`).
//!
//! The hub hands this machine a run in a heartbeat's reply. The runner looks the action up in
//! this machine's own `ignite.toml`, fetches the newest commit of the integration branch,
//! checks it out in a worktree the daemon keeps for actions (`actions/tree` in its home
//! folder) and runs the action's command there. That worktree is not a build tree: no ticket
//! leases it, and its build directories survive from one run to the next, so a later run's
//! build is incremental.
//!
//! The command's output goes to `actions/logs/run-<id>.log`. A line that starts with
//! `ignite_core::actions::STEP_PREFIX` starts a step, which is reported to the hub at once. The
//! runner also reports once a minute while the command runs, so the hub can tell a long step
//! from a machine that stopped. When the command ends, the runner reports the outcome and the
//! end of the log. One run goes at a time: the hub refuses a second run of an action while
//! one is in progress, but may hand out runs of two different actions together, and the runner
//! refuses the second of those with a failed report.

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use ignite_core::actions::{
    ACTION_ENV, Action, ActionOrder, ActionProgress, Actions, LOG_LIMIT, RunState, step_marker,
};
use ignite_core::config::Config;
use ignite_core::ids::Commit;
use ignite_core::traits::{Error, Result};
use ignite_git::{refs, worktree};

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

/// How many run logs the runner keeps.
const KEPT_LOGS: usize = 20;

/// The local branch the actions worktree is created on. Later runs detach `HEAD` from it.
const BRANCH: &str = "ignite-actions";

/// Runs actions for this machine.
#[derive(Clone)]
pub struct ActionRunner {
    actions: Actions,
    repo: PathBuf,
    remote: String,
    /// The branch whose newest commit each run builds: the integration branch.
    branch: String,
    /// The folder that holds the worktree and the logs.
    dir: PathBuf,
    reports: Arc<dyn ActionReports>,
    busy: Arc<AtomicBool>,
}

impl ActionRunner {
    /// A runner for the actions in `config`, keeping its worktree and logs under `dir`.
    pub fn new(
        config: &Config,
        repo: &Path,
        dir: PathBuf,
        reports: Arc<dyn ActionReports>,
    ) -> ActionRunner {
        ActionRunner {
            actions: config.actions.clone(),
            repo: repo.to_owned(),
            remote: config.repository.remote.clone(),
            branch: config.repository.staging.clone(),
            dir,
            reports,
            busy: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The worktree that actions run in.
    pub fn tree(&self) -> PathBuf {
        self.dir.join("tree")
    }

    /// Starts each run in `orders` on a thread of its own, and returns those threads.
    pub fn heard(&self, orders: &[ActionOrder]) -> Vec<std::thread::JoinHandle<()>> {
        let mut started = Vec::new();
        for order in orders {
            let Some(action) = self.actions.find(&order.action).cloned() else {
                self.send(&finished(
                    order.run,
                    RunState::Failed,
                    format!("this machine's ignite.toml has no action {}", order.action),
                    String::new(),
                ));
                continue;
            };
            if self.busy.swap(true, Ordering::SeqCst) {
                self.send(&finished(
                    order.run,
                    RunState::Failed,
                    "this machine is already running an action".to_owned(),
                    String::new(),
                ));
                continue;
            }
            let runner = self.clone();
            let run = order.run;
            let spawned = std::thread::Builder::new()
                .name(format!("ignite-action-{run}"))
                .spawn(move || {
                    let report = runner.run(run, &action);
                    runner.busy.store(false, Ordering::SeqCst);
                    runner.send(&report);
                });
            match spawned {
                Ok(handle) => started.push(handle),
                Err(error) => {
                    self.busy.store(false, Ordering::SeqCst);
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

    /// Runs `action` as run `run`, and returns the final report.
    fn run(&self, run: i64, action: &Action) -> ActionProgress {
        let first = action
            .steps
            .first()
            .cloned()
            .unwrap_or_else(|| "Running".to_owned());
        self.send(&ActionProgress {
            run,
            state: RunState::Running,
            step: Some(first.clone()),
            commit: None,
            message: None,
            log: None,
        });
        let commit = match self.checkout() {
            Ok(commit) => commit,
            Err(error) => {
                return finished(
                    run,
                    RunState::Failed,
                    format!("could not check out {}: {error}", self.branch),
                    String::new(),
                );
            }
        };
        self.send(&ActionProgress {
            run,
            state: RunState::Running,
            step: Some(first.clone()),
            commit: Some(commit),
            message: None,
            log: None,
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
        let (state, message) = self.command(run, action, first, &mut output);
        finished(run, state, message, output.text())
    }

    /// Fetches the integration branch and checks out its newest commit in the worktree.
    fn checkout(&self) -> Result<Commit> {
        let tip = refs::remote_tip(&self.repo, &self.remote, &self.branch)?;
        let tree = self.tree();
        if tree.join(".git").exists() {
            worktree::checkout_detached(&tree, &tip)?;
        } else {
            fs::create_dir_all(&self.dir).map_err(|e| Error::Io(e.to_string()))?;
            worktree::add(&self.repo, &tree, BRANCH, &tip)?;
        }
        Ok(tip)
    }

    /// Runs the command, reporting each step it marks, until it exits or runs out of time.
    fn command(
        &self,
        run: i64,
        action: &Action,
        first: String,
        output: &mut Output,
    ) -> (RunState, String) {
        let mut command = Command::new(&action.command[0]);
        command
            .args(&action.command[1..])
            .current_dir(self.tree())
            .env(ACTION_ENV, &action.id)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                return (
                    RunState::Failed,
                    format!("could not start {}: {error}", action.command[0]),
                );
            }
        };
        let (lines, received) = mpsc::channel();
        let readers: Vec<_> = [
            child
                .stdout
                .take()
                .map(|out| Box::new(out) as Box<dyn Read + Send>),
            child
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
        let limit = Duration::from_secs_f64(action.limit_minutes * 60.0);
        let started = Instant::now();
        let mut step = first;
        let mut reported = Instant::now();
        let mut timed_out = false;
        loop {
            match received.recv_timeout(Duration::from_secs(1)) {
                Ok(line) => {
                    if let Some(name) = step_marker(&line) {
                        name.clone_into(&mut step);
                        reported = Instant::now();
                        self.send(&running(run, &step));
                    }
                    output.push(line);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if reported.elapsed() >= KEEPALIVE {
                reported = Instant::now();
                self.send(&running(run, &step));
            }
            if started.elapsed() >= limit {
                timed_out = true;
                let _ = child.kill();
                break;
            }
        }
        let status = child.wait();
        // A program the command started may still hold the pipes open; the readers end when
        // it does, so they are not waited for after a timeout.
        if !timed_out {
            for reader in readers {
                let _ = reader.join();
            }
        }
        match status {
            _ if timed_out => (
                RunState::Failed,
                format!("{step} ran past the {} minute limit", action.limit_minutes),
            ),
            Ok(status) if status.success() => (RunState::Succeeded, String::new()),
            Ok(status) => (
                RunState::Failed,
                format!("{step} failed: {}", exit_text(status)),
            ),
            Err(error) => (
                RunState::Failed,
                format!("could not wait for the command: {error}"),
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

fn exit_text(status: std::process::ExitStatus) -> String {
    status.code().map_or_else(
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
