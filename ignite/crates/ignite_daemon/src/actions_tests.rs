use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use ignite_core::protocol::Usage;

use super::*;

static NEXT: AtomicU32 = AtomicU32::new(0);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[derive(Default)]
struct Recorder(Mutex<Vec<ActionProgress>>);

impl ActionReports for Recorder {
    fn report(&self, progress: &ActionProgress) -> Result<()> {
        self.0.lock().unwrap().push(progress.clone());
        Ok(())
    }
}

/// Runs a command at once in place of the supervisor, after the test lets it start, with the
/// cores a grant of three would give it. It writes the command's output to a file, as a
/// supervisor does, and names that file when the command starts.
struct GateLauncher {
    /// Told when a run asks for cores.
    asked: Mutex<mpsc::Sender<()>>,
    /// Lets the waiting run start.
    granted: Mutex<mpsc::Receiver<()>>,
    runs: Mutex<Vec<CommandSpec>>,
}

impl Launcher for GateLauncher {
    fn run(&self, spec: &CommandSpec) -> RunResult {
        self.run_with_output(spec, &|_| {})
    }

    fn run_with_output(&self, spec: &CommandSpec, output: &dyn Fn(&Path)) -> RunResult {
        self.runs.lock().unwrap().push(spec.clone());
        self.asked.lock().unwrap().send(()).unwrap();
        self.granted.lock().unwrap().recv().unwrap();
        let grant = crate::sched::Grant {
            id: 1,
            cores: 3,
            resources: Vec::new(),
            queued_s: 0,
            cores_file: None,
            priority_ticket: None,
            urgency: None,
        };
        let log = spec.cwd.with_file_name("output.log");
        let file = fs::File::create(&log).unwrap();
        let mut child = Command::new(&spec.args[0])
            .args(&spec.args[1..])
            .current_dir(&spec.cwd)
            .envs(spec.env.iter().cloned().chain(grant.env()))
            .stdout(file.try_clone().unwrap())
            .stderr(file)
            .spawn()
            .unwrap();
        output(&log);
        let status = child.wait().unwrap();
        RunResult {
            exit: status.code(),
            output: log,
            usage: Usage::default(),
            hung: false,
        }
    }
}

/// A remote whose `staging` and `master` hold `script.sh` and an `ignite.toml` with the actions
/// in `actions` (`[[actions.run]]` tables), a clone of it, and a runner for those actions.
struct Rig {
    root: PathBuf,
    seed: PathBuf,
    runner: ActionRunner,
    reports: Arc<Recorder>,
    asked: mpsc::Receiver<()>,
    grant: mpsc::Sender<()>,
    launcher: Arc<GateLauncher>,
}

impl Rig {
    /// A rig with one action, `app`, that runs the script with `sh`.
    fn new(script: &str, limit_minutes: f64) -> Rig {
        let rig = Rig::with(&format!(
            r#"
[[actions.run]]
id = "app"
label = "App"
machine = "m1"
command = ["sh", "script.sh"]
steps = ["Building", "Installing"]
limit_minutes = {limit_minutes}
"#
        ));
        rig.commit("staging", script);
        rig.clone_remote();
        rig
    }

    fn with(actions: &str) -> Rig {
        let root = ignite_core::test_files::temp_dir().join(format!(
            "ignite-actions-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = ignite_os::paths::canonicalize(&root).unwrap();
        let (remote, seed) = (root.join("remote.git"), root.join("seed"));
        fs::create_dir_all(&remote).unwrap();
        fs::create_dir_all(&seed).unwrap();
        git(&remote, &["init", "--quiet", "--bare", "-b", "staging"]);
        git(&seed, &["init", "--quiet", "-b", "staging"]);
        git(
            &seed,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        let text = config_text(actions);
        fs::write(seed.join("ignite.toml"), &text).unwrap();
        let config = Config::parse("ignite.toml", &text).unwrap();
        let (asked_tx, asked) = mpsc::channel();
        let (grant, granted) = mpsc::channel();
        let launcher = Arc::new(GateLauncher {
            asked: Mutex::new(asked_tx),
            granted: Mutex::new(granted),
            runs: Mutex::new(Vec::new()),
        });
        let reports = Arc::new(Recorder::default());
        let runner = ActionRunner::new(
            &config,
            &root.join("repo"),
            root.join("actions"),
            reports.clone(),
            launcher.clone(),
        );
        Rig {
            root,
            seed,
            runner,
            reports,
            asked,
            grant,
            launcher,
        }
    }

    /// Clones the remote as the machine's checkout.
    fn clone_remote(&self) {
        let remote = self.root.join("remote.git");
        git(
            &self.root,
            &["clone", "--quiet", remote.to_str().unwrap(), "repo"],
        );
    }

    /// Commits `script` on top of what the seed has and pushes it to `branch`.
    fn commit(&self, branch: &str, script: &str) -> String {
        fs::write(self.seed.join("script.sh"), script).unwrap();
        git(&self.seed, &["add", "-A"]);
        git(&self.seed, &["commit", "--quiet", "-m", "script"]);
        git(
            &self.seed,
            &["push", "--quiet", "origin", &format!("HEAD:{branch}")],
        );
        git(&self.seed, &["rev-parse", "HEAD"])
    }

    /// Starts runs of `orders` (run number, action) at once and returns their threads.
    fn start(&self, orders: &[(i64, &str)]) -> Vec<std::thread::JoinHandle<()>> {
        self.reports.0.lock().unwrap().clear();
        let orders: Vec<_> = orders
            .iter()
            .map(|(run, action)| ActionOrder {
                run: *run,
                action: (*action).to_owned(),
            })
            .collect();
        self.runner.heard(&orders)
    }

    /// Runs the action as run `run` and returns the reports it sent.
    fn run(&self, run: i64, action: &str) -> Vec<ActionProgress> {
        for handle in self.start(&[(run, action)]) {
            handle.join().unwrap();
        }
        self.reports()
    }

    fn reports(&self) -> Vec<ActionProgress> {
        self.reports.0.lock().unwrap().clone()
    }
}

fn config_text(actions: &str) -> String {
    format!(
        r#"
[repository]
remote = "origin"
staging = "staging"
master = "master"
trees = "trees"
checks = "checks"

[hub]
url = "http://127.0.0.1:0"
project = "pj"

[gate]
threshold = 0.004

[machine.m1]
os = "macos"
{actions}"#
    )
}

#[test]
fn a_run_reports_each_marked_step_and_ends_with_the_log() {
    let rig = Rig::new(
        "echo compiling\necho 'ignite-step: Installing' >&2\necho \"action $IGNITE_ACTION\"\n",
        60.0,
    );
    let reports = rig.run(7, "app");
    let steps: Vec<_> = reports
        .iter()
        .map(|report| (report.state, report.step.as_deref()))
        .collect();
    assert_eq!(
        steps,
        [
            (RunState::Running, Some("Building")),
            (RunState::Running, Some("Building")),
            (RunState::Running, Some("Installing")),
            (RunState::Succeeded, None),
        ]
    );
    let commit = git(&rig.runner.tree("app"), &["rev-parse", "HEAD"]);
    assert_eq!(
        reports[1].commit.as_ref().map(ToString::to_string),
        Some(commit)
    );
    let log = reports[3].log.as_deref().unwrap();
    assert!(log.contains("compiling\n"), "{log}");
    assert!(log.contains("action app\n"), "{log}");
    assert!(rig.runner.dir.join("logs/run-7.log").is_file());

    // The next run builds the branch's new tip in the same worktree, keeping untracked files.
    fs::write(rig.runner.tree("app").join("build-output"), "kept").unwrap();
    let newer = rig.commit("staging", "exit 0\n");
    let reports = rig.run(8, "app");
    assert_eq!(
        reports[1].commit.as_ref().map(ToString::to_string),
        Some(newer)
    );
    assert_eq!(reports.last().unwrap().state, RunState::Succeeded);
    assert!(rig.runner.tree("app").join("build-output").is_file());
}

#[test]
fn a_failed_command_names_the_step_it_failed_in() {
    let rig = Rig::new("echo 'ignite-step: Installing'\nexit 3\n", 60.0);
    let last = rig.run(1, "app").pop().unwrap();
    assert_eq!(last.state, RunState::Failed);
    assert_eq!(
        last.message.as_deref(),
        Some("Installing failed: exit code 3")
    );
}

#[test]
fn a_command_past_its_limit_is_stopped_with_everything_it_started() {
    // A thousandth of a minute is 60 milliseconds. The script starts a program of its own and
    // waits for it, so ending only the script would leave that program running.
    let rig = Rig::new("sleep 30 &\necho $! > sleeper.pid\nwait\n", 0.001);
    let last = rig.run(1, "app").pop().unwrap();
    assert_eq!(last.state, RunState::Failed);
    assert_eq!(last.message.as_deref(), Some("stopped after 0.001 minutes"));
    let pid = fs::read_to_string(rig.runner.tree("app").join("sleeper.pid")).unwrap();
    let alive = Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success(), "the script's sleep {pid} still runs");
}

#[test]
fn actions_at_different_refs_run_at_once_in_trees_of_their_own() {
    let rig = Rig::with(
        r#"
[[actions.run]]
id = "fresh"
label = "Fresh"
machine = "m1"
command = ["sh", "script.sh", "fresh", "verified"]
limit_minutes = 1

[[actions.run]]
id = "verified"
label = "Verified"
machine = "m1"
command = ["sh", "script.sh", "verified", "fresh"]
ref = "master"
limit_minutes = 1
"#,
    );
    // Each run marks that it started, then waits for the other's mark, so neither ends unless
    // both run at once. Run one after the other, the first would reach its limit.
    let marks = rig.root.join("marks");
    fs::create_dir_all(&marks).unwrap();
    let script = |tag: &str| {
        format!(
            "echo \"{tag} $IGNITE_ACTION_REF $IGNITE_ACTION_COMMIT\"\n\
             touch {marks}/$1\n\
             while [ ! -f {marks}/$2 ]; do sleep 0.01; done\n",
            marks = marks.display()
        )
    };
    let verified = rig.commit("master", &script("old"));
    let fresh = rig.commit("staging", &script("new"));
    rig.clone_remote();
    for handle in rig.start(&[(1, "fresh"), (2, "verified")]) {
        handle.join().unwrap();
    }
    let reports = rig.reports();
    let last = |run: i64| reports.iter().rfind(|r| r.run == run).unwrap().clone();
    let commit = |run: i64| {
        reports
            .iter()
            .find_map(|r| (r.run == run).then(|| r.commit.clone()).flatten())
            .map(|c| c.to_string())
    };
    assert_eq!(last(1).state, RunState::Succeeded, "{reports:?}");
    assert_eq!(last(2).state, RunState::Succeeded, "{reports:?}");
    assert_eq!(commit(1), Some(fresh.clone()));
    assert_eq!(commit(2), Some(verified.clone()));
    let log = |run: i64| last(run).log.unwrap();
    assert!(
        log(1).contains(&format!("new staging {fresh}")),
        "{}",
        log(1)
    );
    assert!(
        log(2).contains(&format!("old master {verified}")),
        "{}",
        log(2)
    );
    let head = |action: &str| git(&rig.runner.tree(action), &["rev-parse", "HEAD"]);
    assert_eq!(head("fresh"), fresh);
    assert_eq!(head("verified"), verified);
}

#[test]
fn a_second_run_of_a_running_action_is_refused() {
    let rig = Rig::new("exit 0\n", 60.0);
    let mut handles = rig.start(&[(1, "app"), (2, "app")]);
    for handle in handles.drain(..) {
        handle.join().unwrap();
    }
    let reports = rig.reports();
    let second: Vec<_> = reports.iter().filter(|r| r.run == 2).collect();
    assert_eq!(second.len(), 1, "{reports:?}");
    assert_eq!(second[0].state, RunState::Failed);
    assert_eq!(
        second[0].message.as_deref(),
        Some("this machine is already running app")
    );
    let first = reports.iter().rfind(|r| r.run == 1).unwrap();
    assert_eq!(first.state, RunState::Succeeded);
    // Once the first run has ended, the action runs again.
    assert_eq!(rig.run(3, "app").pop().unwrap().state, RunState::Succeeded);
}

#[test]
fn a_batch_command_waits_for_cores_from_the_scheduler() {
    let rig = Rig::with(
        r#"
[[actions.run]]
id = "nightly"
label = "Nightly"
machine = "m1"
command = ["sh", "script.sh"]
steps = ["Building", "Testing"]
class = "batch"
limit_minutes = 90
"#,
    );
    rig.commit(
        "staging",
        "echo \"cores $IGNITE_CORES\"\necho 'ignite-step: Testing'\nprintf 'no newline'\n",
    );
    rig.clone_remote();
    let handles = rig.start(&[(4, "nightly")]);
    rig.asked.recv().unwrap();
    // The command has asked for cores and has none yet.
    let waiting = rig.reports();
    let last = waiting.last().unwrap();
    assert_eq!(last.state, RunState::Running);
    assert_eq!(last.step.as_deref(), Some(WAITING_STEP));
    assert!(last.commit.is_some());
    assert!(
        waiting.iter().all(|r| r.step.as_deref() != Some("Testing")),
        "{waiting:?}"
    );
    rig.grant.send(()).unwrap();
    for handle in handles {
        handle.join().unwrap();
    }
    let reports = rig.reports();
    let steps: Vec<_> = reports
        .iter()
        .map(|r| (r.state, r.step.as_deref()))
        .collect();
    assert_eq!(
        steps,
        [
            (RunState::Running, Some("Building")),
            (RunState::Running, Some(WAITING_STEP)),
            (RunState::Running, Some("Building")),
            (RunState::Running, Some("Testing")),
            (RunState::Succeeded, None),
        ]
    );
    let log = reports.last().unwrap().log.clone().unwrap();
    assert!(log.contains("cores 3\n"), "{log}");
    assert!(log.ends_with("no newline\n"), "{log}");
    let runs = rig.launcher.runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].class, Class::Batch);
    assert_eq!(runs[0].hang_limit_s, Some(90 * 60));
    assert_eq!(runs[0].cwd, rig.runner.tree("nightly"));
}

#[test]
fn an_action_this_machine_does_not_list_fails_without_running() {
    let rig = Rig::new("exit 0\n", 60.0);
    let reports = rig.run(1, "toaster");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].state, RunState::Failed);
    assert!(!rig.runner.tree("toaster").exists());
    assert!(!rig.runner.dir.join("app").exists());
}

#[test]
fn a_new_action_is_found_without_restart_and_waits_for_its_command_on_master() {
    let rig = Rig::with("");
    rig.commit("master", "touch ran\n");
    git(&rig.seed, &["push", "--quiet", "origin", "HEAD:staging"]);
    rig.clone_remote();

    let action = r#"
[[actions.run]]
id = "app"
label = "App"
machine = "m1"
ref = "master"
command = ["sh", "script.sh"]
"#;
    fs::write(rig.seed.join("ignite.toml"), config_text(action)).unwrap();
    rig.commit("staging", "touch ran\n");

    let reports = rig.run(1, "app");
    let last = reports.last().unwrap();
    assert_eq!(last.state, RunState::Skipped, "{reports:?}");
    assert!(last.commit.is_some());
    let message = last.message.clone().unwrap();
    assert!(message.contains("does not list this action"), "{message}");
    assert!(!rig.runner.tree("app").join("ran").exists());

    let changed = action.replace("script.sh", "other.sh");
    fs::write(rig.seed.join("ignite.toml"), config_text(&changed)).unwrap();
    rig.commit("master", "touch ran\n");
    let reports = rig.run(2, "app");
    let last = reports.last().unwrap();
    assert_eq!(last.state, RunState::Skipped, "{reports:?}");
    assert!(!rig.runner.tree("app").join("ran").exists());

    fs::write(rig.seed.join("ignite.toml"), config_text(action)).unwrap();
    rig.commit("master", "touch ran\n");
    let reports = rig.run(3, "app");
    assert_eq!(reports.last().unwrap().state, RunState::Succeeded);
    assert!(rig.runner.tree("app").join("ran").is_file());
}
