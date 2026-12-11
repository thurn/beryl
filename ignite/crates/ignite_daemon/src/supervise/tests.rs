//! `ignite run`'s arguments and reply, against the fake launcher. The supervisor itself is
//! tested through the `ignite` executable in `ignite_cli`'s `tests/integration/supervise.rs`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use ignite_core::protocol::Usage;

use ignite_core::config::Config;
use ignite_core::fakes::{FakeBuilds, FakeClock, FakeGit, FakeHub, FakeLauncher};
use ignite_core::ids::MachineId;
use ignite_core::time::Timestamp;

use std::time::SystemTime;

use super::*;
use crate::supervise::{COLLECTED, OUTPUT, SupervisedLauncher};

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn context(launcher: Arc<FakeLauncher>) -> Context {
    let text = r#"
        [repository]
        remote = "origin"
        staging = "staging"
        master = "master"
        trees = "trees"
        checks = "checks"
        [hub]
        url = "http://localhost:1"
        project = "test"
        [gate]
        threshold = 0.01
        cap = 10
        [machine.local]
        ticket_trees = 1
        landing_trees = 1
    "#;
    Context {
        config: Config::parse("ignite.toml", text).unwrap(),
        repo: PathBuf::from("/repo"),
        machine: MachineId::new("m-1").unwrap(),
        clock: Arc::new(FakeClock::new(Timestamp::EPOCH)),
        hub: Arc::new(FakeHub::default()),
        git: Arc::new(FakeGit::default()),
        launcher,
        builds: Arc::new(FakeBuilds::default()),
        session: None,
        tree: None,
    }
}

fn request(args: &[&str]) -> Request {
    Request {
        verb: "run".to_owned(),
        args: strings(args),
        cwd: PathBuf::from("/trees/tree-01"),
        session: None,
        wait_s: 540,
        pid: None,
    }
}

#[test]
fn run_args_take_class_ticket_and_cores_before_the_command() {
    let args = parse_run_args(&strings(&[
        "--class", "batch", "--ticket", "Tix1t.12", "--cores", "4", "--", "just", "--games", "2000",
    ]))
    .unwrap();
    assert_eq!(args.class, Class::Batch);
    assert_eq!(args.ticket.unwrap().as_str(), "Tix1t.12");
    assert_eq!(args.cores, Some(4));
    assert_eq!(args.command, strings(&["just", "--games", "2000"]));
    assert!(!args.grows);
    assert!(
        parse_run_args(&strings(&["--grows", "--", "record"]))
            .unwrap()
            .grows
    );

    let plain = parse_run_args(&strings(&["--", "cargo", "build"])).unwrap();
    assert_eq!(
        (plain.class, plain.ticket, plain.cores),
        (Class::Agent, None, None)
    );
}

#[test]
fn a_hang_limit_is_a_time_and_declares_how_long_the_run_may_take() {
    for (given, seconds) in [("5400", 5400), ("90m", 5400), ("8h", 28_800), ("30s", 30)] {
        let args = parse_run_args(&strings(&["--hang-limit", given, "--", "just", "x"])).unwrap();
        assert_eq!(
            (args.hang_limit_s, args.declared),
            (seconds, true),
            "{given}"
        );
        assert_eq!(
            declared_limit_s(&strings(&["--hang-limit", given, "--", "just", "x"])),
            Some(seconds)
        );
    }
    for bad in ["0", "0h", "8d", "h", "soon", "-5"] {
        assert!(
            parse_run_args(&strings(&["--hang-limit", bad, "--", "x"])).is_err(),
            "{bad}"
        );
    }
    let plain = parse_run_args(&strings(&["--", "just", "x"])).unwrap();
    assert_eq!(
        (plain.hang_limit_s, plain.declared),
        (DEFAULT_HANG_LIMIT_S, false)
    );
    assert_eq!(declared_limit_s(&strings(&["--", "just", "x"])), None);
}

#[test]
fn the_command_is_told_where_to_write_its_progress() {
    let launcher = Arc::new(FakeLauncher::default());
    let ctx = context(Arc::clone(&launcher));
    RunVerb.run(&ctx, &request(&["--", "just", "x"]));
    let env = &launcher.runs()[0].env;
    assert!(
        env.iter()
            .any(|(name, path)| name == PROGRESS_ENV && !path.is_empty()),
        "{env:?}"
    );
}

#[test]
fn the_last_line_of_the_progress_file_becomes_the_runs_step() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-run-progress-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("progress.txt");
    let steps = crate::steps::Steps::new(Arc::new(FakeClock::new(Timestamp::EPOCH)));
    let activity = steps.begin(
        crate::steps::Kind::Verb("run".to_owned()),
        crate::steps::Work::default(),
    );
    let (finished, heard) = std::sync::mpsc::channel();
    drop(finished);
    // No file yet: the step stays as it was.
    watch_progress(&path, &activity, &heard);
    assert_eq!(activity.timing().1, None);
    fs::write(
        &path,
        format!("game 1 of 20\ngame 2 of 20 {}\n\n", "x".repeat(200)),
    )
    .unwrap();
    watch_progress(&path, &activity, &heard);
    let (step, _) = activity.timing().1.unwrap();
    assert!(step.starts_with("progress: game 2 of 20 xxx"), "{step}");
    assert_eq!(step.chars().count(), "progress: ".len() + PROGRESS_CHARS);
}

#[test]
fn run_args_without_a_command_or_with_a_bad_class_are_usage_errors() {
    assert!(parse_run_args(&strings(&["--class", "batch"])).is_err());
    assert!(parse_run_args(&strings(&["--class", "urgent", "--", "x"])).is_err());
    assert!(parse_run_args(&strings(&["--cores", "many", "--", "x"])).is_err());
    assert!(parse_run_args(&strings(&["cargo", "build"])).is_err());
}

#[test]
fn the_run_verb_hands_the_command_to_the_launcher_in_the_callers_directory() {
    let launcher = Arc::new(FakeLauncher::default());
    let ctx = context(Arc::clone(&launcher));
    let reply = RunVerb.run(
        &ctx,
        &request(&[
            "--class", "batch", "--ticket", "Tix1t.12", "--", "just", "x",
        ]),
    );
    assert_eq!(reply.exit, Exit::Success);
    let runs = launcher.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, strings(&["just", "x"]));
    assert_eq!(runs[0].cwd, PathBuf::from("/trees/tree-01"));
    assert_eq!(runs[0].class, Class::Batch);
    assert_eq!(runs[0].ticket.as_ref().unwrap().as_str(), "Tix1t.12");
    assert!(runs[0].cores >= 1);
}

#[test]
fn a_failed_command_replies_check_failed_with_its_exit_and_the_end_of_its_output() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-run-reply-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let output = dir.join("output.log");
    let lines: Vec<String> = (1..=100).map(|n| format!("line {n}")).collect();
    fs::write(&output, lines.join("\n")).unwrap();
    let launcher = Arc::new(FakeLauncher::default());
    launcher.script(
        &["cargo"],
        RunResult {
            exit: Some(101),
            output: output.clone(),
            usage: Usage {
                wall_s: 12.4,
                ..Usage::default()
            },
            hung: false,
        },
    );
    let reply = RunVerb.run(&context(launcher), &request(&["--", "cargo", "test"]));
    fs::remove_dir_all(&dir).unwrap();

    assert_eq!(reply.exit, Exit::CheckFailed);
    let text: Vec<&str> = reply.text.lines().collect();
    assert_eq!(text[0], "failed   cargo test in 12 s: exit 101");
    assert_eq!(text[1], "line 71");
    assert_eq!(text[TAIL_LINES], "line 100");
    assert_eq!(
        text.last().unwrap(),
        &format!("output   {}", output.display())
    );
    assert!(text.len() <= 40);
    let json = reply.json.unwrap();
    assert_eq!(json["exit"], 101);
}

#[test]
fn a_run_has_a_hang_limit_unless_asked_for_another() {
    let launcher = Arc::new(FakeLauncher::default());
    let ctx = context(Arc::clone(&launcher));
    RunVerb.run(&ctx, &request(&["--", "cargo", "test"]));
    RunVerb.run(
        &ctx,
        &request(&["--hang-limit", "60", "--", "cargo", "test"]),
    );
    let limits: Vec<Option<u64>> = launcher.runs().iter().map(|r| r.hang_limit_s).collect();
    assert_eq!(limits, [Some(DEFAULT_HANG_LIMIT_S), Some(60)]);
    assert!(parse_run_args(&strings(&["--hang-limit", "0", "--", "x"])).is_err());
    assert!(parse_run_args(&strings(&["--hang-limit", "soon", "--", "x"])).is_err());
}

#[test]
fn a_command_ended_as_hung_is_reported_as_failed() {
    let result = RunResult {
        exit: None,
        output: PathBuf::from("/runs/1/output.log"),
        usage: Usage::default(),
        hung: true,
    };
    let reply = render(&strings(&["cargo", "test"]), &result);
    assert_eq!(reply.exit, Exit::CheckFailed);
    assert!(
        reply.text.starts_with("failed   cargo test in 0 s: hung"),
        "{}",
        reply.text
    );
}

#[test]
fn a_run_in_the_express_directory_of_a_tree_names_ignite_test_of_the_express_families() {
    let mut ctx = context(Arc::new(FakeLauncher::default()));
    ctx.config.express = Some(ignite_core::config::Express {
        paths: strings(&["tool/**"]),
        tree: PathBuf::from("trees/express"),
        dir: "tool".to_owned(),
        commands: strings(&["cargo test"]),
        families: strings(&["tool", "tool-lint"]),
        inert: Vec::new(),
    });
    let run_in = |cwd: &str| {
        let mut req = request(&["--", "cargo", "test"]);
        req.cwd = PathBuf::from(cwd);
        RunVerb.run(&ctx, &req).text
    };
    let hinted = run_in("/repo/trees/tree-01/tool/crates");
    assert!(
        hinted.contains("hint     `ignite test tool: tool-lint:` runs"),
        "{hinted}"
    );
    assert!(!run_in("/repo/trees/tree-01/rust").contains("hint"));
    assert!(!run_in("/repo/tool").contains("hint"), "the main checkout");
}

#[test]
fn a_duplicate_ignite_run_in_the_same_tree_is_refused_with_the_active_handle() {
    let handles = crate::handles::Handles::new(Arc::new(ignite_core::fakes::FakeClock::new(
        ignite_core::time::Timestamp::EPOCH,
    )));
    let mut ctx = context(Arc::new(FakeLauncher::default()));
    let tree = ignite_core::ids::TreeId::new("tree-02").unwrap();
    ctx.tree = Some(tree.clone());
    let first = request(&["--", "just", "fuzz"]);
    let handle = handles.create_for("run", None, Some(&tree), Some(&first));

    let dup = duplicate_run_reply(
        &handles,
        &ctx,
        &request(&["--cores", "2", "--", "just", "fuzz"]),
    )
    .expect("duplicate run refused");
    assert_eq!(dup.exit, Exit::Conflict);
    assert!(dup.text.contains(handle.as_str()), "{}", dup.text);
    assert!(dup.text.contains("ignite wait"), "{}", dup.text);

    assert!(
        duplicate_run_reply(&handles, &ctx, &request(&["--", "just", "fmt"])).is_none(),
        "a different command is allowed"
    );

    handles.finish(&handle, Reply::text(Exit::Success, "done"));
    assert!(
        duplicate_run_reply(&handles, &ctx, &request(&["--", "just", "fuzz"])).is_none(),
        "once finished, the same command may run again"
    );
}

/// Makes a run directory under `runs` with `bytes` of output, collected `age_s` seconds before
/// `now` unless `age_s` is `None`.
fn run_dir(runs: &std::path::Path, name: &str, bytes: usize, age_s: Option<u64>, now: SystemTime) {
    let dir = runs.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(OUTPUT), vec![b'x'; bytes]).unwrap();
    if let Some(age) = age_s {
        let collected = fs::File::create(dir.join(COLLECTED)).unwrap();
        collected
            .set_modified(now - std::time::Duration::from_secs(age))
            .unwrap();
    }
}

fn temp_runs(name: &str) -> PathBuf {
    let runs = ignite_core::test_files::temp_dir().join(format!("retain-{name}"));
    let _ = fs::remove_dir_all(&runs);
    fs::create_dir_all(&runs).unwrap();
    runs
}

#[test]
fn collected_runs_over_the_byte_budget_are_deleted_oldest_first() {
    let runs = temp_runs("budget");
    let now = SystemTime::now();
    run_dir(&runs, "old", 100, Some(3000), now);
    run_dir(&runs, "middle", 100, Some(2000), now);
    run_dir(&runs, "new", 100, Some(1000), now);
    run_dir(&runs, "old-marked", 100, Some(4000), now);
    fs::write(
        runs.join("old-marked").join(OUTPUT).with_extension("keep"),
        "",
    )
    .unwrap();
    let launcher = SupervisedLauncher::with_command(Vec::new(), runs.clone());
    // 400 bytes held, 250 allowed: the two oldest unmarked runs go, and the marked one stays.
    assert_eq!(launcher.prune_to(now, 250), 2);
    assert!(!runs.join("old").exists());
    assert!(!runs.join("middle").exists());
    assert!(runs.join("new").exists());
    assert!(runs.join("old-marked").exists());
    // Marked runs go only after every unmarked one.
    assert_eq!(launcher.prune_to(now, 150), 1);
    assert!(!runs.join("new").exists());
    assert_eq!(launcher.prune_to(now, 50), 1);
    assert!(!runs.join("old-marked").exists());
    let _ = fs::remove_dir_all(&runs);
}

#[test]
fn uncollected_runs_over_the_byte_budget_are_kept() {
    let runs = temp_runs("uncollected");
    let now = SystemTime::now();
    run_dir(&runs, "running", 500, None, now);
    run_dir(&runs, "done", 100, Some(10), now);
    let launcher = SupervisedLauncher::with_command(Vec::new(), runs.clone());
    assert_eq!(launcher.prune_to(now, 0), 1);
    assert!(runs.join("running").exists());
    assert!(!runs.join("done").exists());
    let _ = fs::remove_dir_all(&runs);
}
