use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::AtomicU32;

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

/// A remote whose `staging` holds `script.sh`, a clone of it, and a runner for one action that
/// runs the script with `sh`.
struct Rig {
    seed: PathBuf,
    runner: ActionRunner,
    reports: Arc<Recorder>,
}

impl Rig {
    fn new(script: &str, limit_minutes: f64) -> Rig {
        let root = ignite_core::test_files::temp_dir().join(format!(
            "ignite-actions-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = ignite_os::paths::canonicalize(&root).unwrap();
        let (remote, seed, repo) = (
            root.join("remote.git"),
            root.join("seed"),
            root.join("repo"),
        );
        fs::create_dir_all(&remote).unwrap();
        fs::create_dir_all(&seed).unwrap();
        git(&remote, &["init", "--quiet", "--bare", "-b", "staging"]);
        git(&seed, &["init", "--quiet", "-b", "staging"]);
        git(
            &seed,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        let rig_seed = seed.clone();
        let rig = |reports: Arc<Recorder>| {
            let config = Config::parse(
                "ignite.toml",
                &format!(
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

[[actions.run]]
id = "app"
label = "App"
machine = "m1"
command = ["sh", "script.sh"]
steps = ["Building", "Installing"]
limit_minutes = {limit_minutes}
"#
                ),
            )
            .unwrap();
            ActionRunner::new(&config, &repo, root.join("actions"), reports)
        };
        let reports = Arc::new(Recorder::default());
        let made = Rig {
            seed: rig_seed,
            runner: rig(reports.clone()),
            reports,
        };
        made.commit(script);
        git(
            &root,
            &["clone", "--quiet", remote.to_str().unwrap(), "repo"],
        );
        made
    }

    /// Commits `script` on `staging` and pushes it.
    fn commit(&self, script: &str) -> String {
        fs::write(self.seed.join("script.sh"), script).unwrap();
        git(&self.seed, &["add", "-A"]);
        git(&self.seed, &["commit", "--quiet", "-m", "script"]);
        git(&self.seed, &["push", "--quiet", "origin", "staging"]);
        git(&self.seed, &["rev-parse", "HEAD"])
    }

    /// Runs the action as run `run` and returns the reports it sent.
    fn run(&self, run: i64, action: &str) -> Vec<ActionProgress> {
        self.reports.0.lock().unwrap().clear();
        for handle in self.runner.heard(&[ActionOrder {
            run,
            action: action.to_owned(),
        }]) {
            handle.join().unwrap();
        }
        self.reports.0.lock().unwrap().clone()
    }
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
    let commit = git(&rig.runner.tree(), &["rev-parse", "HEAD"]);
    assert_eq!(
        reports[1].commit.as_ref().map(ToString::to_string),
        Some(commit)
    );
    let log = reports[3].log.as_deref().unwrap();
    assert!(log.contains("compiling\n"), "{log}");
    assert!(log.contains("action app\n"), "{log}");
    assert!(rig.runner.dir.join("logs/run-7.log").is_file());

    // The next run builds the branch's new tip in the same worktree, keeping untracked files.
    fs::write(rig.runner.tree().join("build-output"), "kept").unwrap();
    let newer = rig.commit("exit 0\n");
    let reports = rig.run(8, "app");
    assert_eq!(
        reports[1].commit.as_ref().map(ToString::to_string),
        Some(newer)
    );
    assert_eq!(reports.last().unwrap().state, RunState::Succeeded);
    assert!(rig.runner.tree().join("build-output").is_file());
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
fn a_command_past_its_limit_is_ended() {
    // A thousandth of a minute is 60 milliseconds.
    let rig = Rig::new("sleep 30\n", 0.001);
    let last = rig.run(1, "app").pop().unwrap();
    assert_eq!(last.state, RunState::Failed);
    assert_eq!(
        last.message.as_deref(),
        Some("Building ran past the 0.001 minute limit")
    );
}

#[test]
fn an_action_this_machine_does_not_list_fails_without_running() {
    let rig = Rig::new("exit 0\n", 60.0);
    let reports = rig.run(1, "toaster");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].state, RunState::Failed);
    assert!(!rig.runner.tree().exists());
}
