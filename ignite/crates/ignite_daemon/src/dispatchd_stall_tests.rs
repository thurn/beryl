//! How often a silent worker, or one whose command is stuck, is checked: once per silence or
//! stuck command, whatever the answer.

use super::cli_tests::{cli, tick};
use super::stall::{STUCK_COMMAND_S, STUCK_STEP_S};
use super::tests::{lock, rig, session, ticket_id};
use super::*;
use crate::clid::{FakeCliPool, SessionCheck};
use crate::sched::{GrantRequest, Limits, Scheduler};
use ignite_core::capacity::Floor;
use ignite_core::protocol::Class;
use ignite_core::traits::Clock;

#[test]
#[ignore = "run as the supervisor and its command by the cleanup watchdog test"]
fn cleanup_command_process() {
    use std::io::Write as _;
    use std::path::Path;

    let arg = std::env::args().next_back().unwrap();
    if arg.ends_with("spec.json") {
        println!();
        std::io::stdout().flush().unwrap();
        std::process::exit(crate::supervise::supervise(Path::new(&arg)));
    }
    crate::test_process::ChildGate::wait(&arg);
}

/// A rig whose one worker holds `T.1` and last ran a command at the start.
fn silent_worker() -> (super::tests::Rig, Arc<FakeCliPool>) {
    let rig = rig(&["cli-claude-00000001"]);
    let fake = cli(&rig, 1);
    rig.hold("cli-claude-00000001", "T.1");
    lock(&rig.host.commands).insert(
        session("cli-claude-00000001"),
        SessionCommand {
            command: "test x".to_owned(),
            since: rig.clock.now(),
            running: false,
        },
    );
    tick(&rig);
    rig.clock.advance(SILENT_S);
    (rig, fake)
}

#[test]
fn a_worker_answered_running_is_checked_again_only_after_another_silence() {
    let (rig, fake) = silent_worker();
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Running);
    tick(&rig);
    // The silence has not changed, but the worker was just seen running.
    rig.clock.advance(30.0);
    tick(&rig);
    assert!(fake.sent().is_empty());
    assert!(lock(&rig.host.releases).is_empty());
    rig.clock.advance(SILENT_S - 30.0);
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Idle);
    tick(&rig);
    assert_eq!(fake.sent().len(), 1);
}

#[test]
fn a_release_that_fails_is_retried_at_the_next_check_without_another_reminder() {
    let (rig, fake) = silent_worker();
    *lock(&rig.host.fail_release) = true;
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Idle);
    tick(&rig);
    assert_eq!(fake.sent()[0].text, CONTINUE);
    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
    tick(&rig);
    assert!(lock(&rig.host.releases).is_empty());
    tick(&rig);
    assert_eq!(fake.sent().len(), 1);
    assert_eq!(rig.state_of("cli-claude-00000001"), "stalled");

    *lock(&rig.host.fail_release) = false;
    rig.clock.advance(SILENT_S);
    tick(&rig);
    assert_eq!(fake.sent().len(), 1, "released without a second reminder");
    assert_eq!(
        lock(&rig.host.releases).clone(),
        [(session("cli-claude-00000001"), ticket_id("T.1"))]
    );
}

/// A rig whose one worker holds `T.1`, waits on a background `ignite test` that started now, and
/// has just started the test's step `step`, or reported none.
fn waiting_on_test(command: &str, step: Option<&str>) -> (super::tests::Rig, Arc<FakeCliPool>) {
    let rig = rig(&["cli-claude-00000001"]);
    let fake = cli(&rig, 1);
    rig.hold("cli-claude-00000001", "T.1");
    let now = rig.clock.now();
    lock(&rig.host.commands).insert(
        session("cli-claude-00000001"),
        SessionCommand {
            command: command.to_owned(),
            since: now,
            running: true,
        },
    );
    let verb = |name: &str| RunningVerb {
        verb: name.to_owned(),
        ticket: Some(ticket_id("T.1")),
        handle: None,
        started: now,
        step: step.map(|s| (s.to_owned(), now)),
        build_wait: None,
        admission_waits: Vec::new(),
        declared_s: None,
    };
    let mut verbs = vec![verb("test")];
    if command.starts_with("land") {
        verbs.push(verb("land"));
    }
    lock(&rig.host.verbs).insert(session("cli-claude-00000001"), verbs);
    tick(&rig);
    (rig, fake)
}

#[test]
fn an_idle_worker_with_a_stuck_step_gets_one_message_and_is_released_15_minutes_later() {
    let (rig, fake) = waiting_on_test("wait L-1", Some("listing family b3d-interface"));
    rig.clock.advance(STUCK_STEP_S - 60.0);
    tick(&rig);
    assert!(fake.sent().is_empty());
    assert!(lock(&rig.host.releases).is_empty());
    rig.clock.advance(60.0);
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Idle);
    tick(&rig);
    let sent = fake.sent();
    let prompt = &sent[0].text;
    for part in [
        "`ignite test` has run for 30 min",
        "\"listing family b3d-interface\" for 30 min",
        "make it a dependency of this one",
        "ignite justiciar",
    ] {
        assert!(prompt.contains(part), "{part} missing from: {prompt}");
    }
    rig.clock.advance(IDLE_AFTER_MESSAGE_S - 60.0);
    tick(&rig);
    assert_eq!(fake.sent().len(), 1);
    assert!(lock(&rig.host.releases).is_empty());
    rig.clock.advance(60.0);
    tick(&rig);
    assert_eq!(fake.sent().len(), 1);
    assert_eq!(
        lock(&rig.host.releases).clone(),
        [(session("cli-claude-00000001"), ticket_id("T.1"))]
    );
}

#[test]
fn a_check_with_a_recent_step_keeps_its_ticket_past_the_command_limit() {
    let (rig, fake) = waiting_on_test("check", Some("building tests"));
    let worker = session("cli-claude-00000001");
    fake.set_check(&worker, SessionCheck::WaitingForVerb);
    lock(&rig.host.commands).get_mut(&worker).unwrap().running = false;
    lock(&rig.host.verbs).get_mut(&worker).unwrap()[0].verb = "check".to_owned();
    rig.headless_dispatch
        .note_turn_end(&worker, true, rig.clock.now());
    rig.clock.advance(STUCK_STEP_S);
    tick(&rig);
    assert_eq!(rig.state_of("cli-claude-00000001"), "stalled");

    rig.clock.advance(IDLE_AFTER_MESSAGE_S - 60.0);
    lock(&rig.host.verbs).get_mut(&worker).unwrap()[0].step =
        Some(("listing family script".to_owned(), rig.clock.now()));
    rig.clock.advance(60.0);
    tick(&rig);
    assert_eq!(rig.state_of("cli-claude-00000001"), "working");
    assert!(lock(&rig.host.releases).is_empty());

    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
    tick(&rig);
    assert!(fake.sent().is_empty());
    assert!(lock(&rig.host.releases).is_empty());

    rig.clock
        .advance(STUCK_STEP_S - IDLE_AFTER_MESSAGE_S - 60.0);
    tick(&rig);
    assert_eq!(rig.state_of("cli-claude-00000001"), "stalled");
    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
    tick(&rig);
    assert_eq!(
        lock(&rig.host.releases).as_slice(),
        [(worker, ticket_id("T.1"))]
    );
}

#[test]
fn a_check_keeps_its_ticket_while_its_blocking_build_progresses() {
    let (rig, fake) = waiting_on_test("check", Some("building lint in tree-01"));
    let worker = session("cli-claude-00000001");
    fake.set_check(&worker, SessionCheck::WaitingForVerb);
    lock(&rig.host.commands).get_mut(&worker).unwrap().running = false;
    let blocker = "the build of tests in tree-01 (ignite check C-2) to finish before building lint";
    {
        let mut verbs = lock(&rig.host.verbs);
        let verb = &mut verbs.get_mut(&worker).unwrap()[0];
        verb.verb = "check".to_owned();
        verb.build_wait = Some((blocker.to_owned(), rig.clock.now()));
    }
    rig.headless_dispatch
        .note_turn_end(&worker, true, rig.clock.now());
    for _ in 0..3 {
        rig.clock.advance(STUCK_STEP_S - 60.0);
        lock(&rig.host.verbs).get_mut(&worker).unwrap()[0].build_wait =
            Some((blocker.to_owned(), rig.clock.now()));
        tick(&rig);
        assert_eq!(rig.state_of("cli-claude-00000001"), "working");
        assert!(lock(&rig.host.releases).is_empty());
    }

    // A build that stalls or disappears while its reservation remains stops renewing
    // this timestamp. Even a new step from the waiter does not extend the deadline.
    rig.clock.advance(STUCK_STEP_S - 60.0);
    lock(&rig.host.verbs).get_mut(&worker).unwrap()[0].step =
        Some(("listing more checks".to_owned(), rig.clock.now()));
    tick(&rig);
    assert_eq!(rig.state_of("cli-claude-00000001"), "working");
    rig.clock.advance(60.0);
    tick(&rig);
    assert_eq!(rig.state_of("cli-claude-00000001"), "stalled");
    assert!(lock(&rig.host.releases).is_empty());

    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
    tick(&rig);
    assert_eq!(
        lock(&rig.host.releases).as_slice(),
        [(worker, ticket_id("T.1"))]
    );
    let reasons = lock(&rig.host.release_reasons);
    let (reason, cause) = &reasons[0];
    assert_eq!(*cause, ReleaseCause::TakenBack);
    assert!(reason.contains(blocker), "{reason}");
    assert!(reason.contains("no progress for 45 min"), "{reason}");
}

#[test]
fn the_watchdog_follows_the_managed_run_blocking_tree_cleanup() {
    use std::fs;
    use std::time::Duration;

    use crate::steps::{Kind, Steps, Work};
    use crate::trees::tests::Fixture;

    let (rig, fake) = waiting_on_test("test", Some("building tests in tree-01"));
    let worker = session("cli-claude-00000001");
    fake.set_check(&worker, SessionCheck::WaitingForVerb);
    lock(&rig.host.commands).get_mut(&worker).unwrap().running = false;
    rig.headless_dispatch
        .note_turn_end(&worker, true, rig.clock.now());

    let fixture = Fixture::new(1, 1);
    let lease = fixture.lease("T.1", false);
    let output = lease.path.join("out/compiled");
    fs::create_dir_all(output.parent().unwrap()).unwrap();
    fs::write(&output, "larger than the build ceiling").unwrap();
    let progress = fixture.repo.join("progress.txt");
    let (run, gate) = hold_tree_with_run(&fixture, &lease, &progress);

    let steps = Steps::new(rig.clock.clone());
    let waiter = steps.begin(Kind::Verb("test".to_owned()), Work::default());
    let waits = waiter.subscribe();
    let cleanup = {
        let (trees, waiter) = (fixture.trees.clone(), waiter.clone());
        std::thread::spawn(move || {
            let _entered = waiter.enter();
            trees.prepare_build(&lease.tree, 10, &crate::steps::stop_requested)
        })
    };
    let waiting = waits.recv_timeout(Duration::from_secs(15)).unwrap();
    assert!(waiting.contains("ignite run R-1"), "{waiting}");
    assert!(
        waiting.contains("before cleaning build outputs in tree-01"),
        "{waiting}"
    );
    assert!(output.is_file());
    let refresh = || {
        let (what, at) = waiter.build_wait().unwrap();
        lock(&rig.host.verbs).get_mut(&worker).unwrap()[0].build_wait = Some((what, at));
        at
    };
    assert_eq!(refresh(), rig.clock.now());
    // Rewriting a progress file with a new line of the same length still advances the run.
    for line in ["game 1", "game 2"] {
        rig.clock.advance(STUCK_STEP_S - 60.0);
        fs::write(&progress, line).unwrap();
        assert_eq!(refresh(), rig.clock.now());
        tick(&rig);
        assert_eq!(rig.state_of(worker.as_str()), "working");
    }

    let last_progress = rig.clock.now();
    rig.clock.advance(STUCK_STEP_S - 60.0);
    assert_eq!(refresh(), last_progress);
    tick(&rig);
    assert_eq!(rig.state_of(worker.as_str()), "working");
    rig.clock.advance(60.0);
    tick(&rig);
    assert_eq!(rig.state_of(worker.as_str()), "stalled");
    assert!(lock(&rig.host.releases).is_empty());
    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
    tick(&rig);
    let reasons = lock(&rig.host.release_reasons);
    let (reason, cause) = &reasons[0];
    assert_eq!(*cause, ReleaseCause::TakenBack);
    assert!(reason.contains("ignite run R-1"), "{reason}");
    assert!(reason.contains("no progress for 45 min"), "{reason}");

    gate.release();
    assert_eq!(run.wait().exit, Some(0));
    cleanup.join().unwrap().unwrap();
    assert!(waiter.build_wait().is_none());
    assert!(!output.exists());
}

fn hold_tree_with_run(
    fixture: &crate::trees::tests::Fixture,
    lease: &crate::trees::TreeLease,
    progress: &std::path::Path,
) -> (crate::supervise::Started, crate::test_process::ChildGate) {
    use ignite_core::protocol::Class;
    use ignite_core::traits::CommandSpec;

    use crate::supervise::{PROGRESS_ENV, SupervisedLauncher};
    use crate::test_process::ChildGate;

    let mut role = vec![
        std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        "--exact".to_owned(),
        "dispatchd::stall_tests::cleanup_command_process".to_owned(),
        "--ignored".to_owned(),
        "--nocapture".to_owned(),
        "--".to_owned(),
    ];
    let launcher = SupervisedLauncher::with_command(role.clone(), fixture.repo.join("runs"));
    launcher.attach_trees(&fixture.trees);
    let gate = ChildGate::new();
    role.push(gate.address().to_string());
    let run = launcher
        .start(
            &CommandSpec {
                args: role,
                cwd: lease.path.clone(),
                env: vec![
                    (crate::adopt::HANDLE_VARIABLE.to_owned(), "R-1".to_owned()),
                    (
                        PROGRESS_ENV.to_owned(),
                        progress.to_string_lossy().into_owned(),
                    ),
                ],
                class: Class::Agent,
                cores: 1,
                resources: Vec::new(),
                grows: false,
                tree: Some(lease.tree.clone()),
                ticket: None,
                hang_limit_s: None,
                reserve: None,
            },
            Vec::new(),
            0.0,
        )
        .unwrap();
    gate.wait_started();
    (run, gate)
}

#[test]
fn a_finished_command_gives_the_resumed_worker_a_new_silence_period() {
    let (rig, fake) = waiting_on_test("check", None);
    let worker = session("cli-claude-00000001");
    fake.set_check(&worker, SessionCheck::WaitingForVerb);
    rig.clock.advance(STUCK_COMMAND_S);
    tick(&rig);
    assert!(fake.sent().is_empty());

    lock(&rig.host.verbs).remove(&worker);
    let previous = lock(&rig.host.commands).remove(&worker).unwrap();
    lock(&rig.host.quiet).insert(worker.clone(), previous.since);
    fake.set_check(&worker, SessionCheck::Idle);
    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
    tick(&rig);
    assert!(fake.sent().is_empty());
    assert!(lock(&rig.host.releases).is_empty());
}

#[test]
fn a_command_without_steps_is_stuck_after_45_minutes_and_a_running_worker_is_left_alone() {
    let (rig, fake) = waiting_on_test("wait L-1", None);
    rig.clock.advance(STUCK_COMMAND_S - 60.0);
    tick(&rig);
    assert!(fake.sent().is_empty());
    assert!(lock(&rig.host.releases).is_empty());
    rig.clock.advance(60.0);
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Running);
    tick(&rig);
    rig.clock.advance(60.0);
    tick(&rig);
    assert!(fake.sent().is_empty());
    assert!(lock(&rig.host.releases).is_empty());
    rig.clock.advance(SILENT_S - 60.0);
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Idle);
    tick(&rig);
    assert_eq!(fake.sent().len(), 1);
    assert!(lock(&rig.host.releases).is_empty());
}

#[test]
fn a_worker_that_is_landing_is_never_checked_for_a_stuck_command() {
    let (rig, fake) = waiting_on_test("land", Some("waiting for tip verification"));
    rig.clock.advance(2.0 * STUCK_COMMAND_S);
    tick(&rig);
    assert!(fake.sent().is_empty());
    assert!(lock(&rig.host.releases).is_empty());
}

/// A rig whose one idle worker holds `T.1` and waits on an `ignite run` that started now,
/// declaring `declared` seconds with `--hang-limit` and reporting `step`.
fn waiting_on_run(
    declared: Option<u64>,
    step: Option<&str>,
) -> (super::tests::Rig, Arc<FakeCliPool>) {
    let rig = rig(&["cli-claude-00000001"]);
    let fake = cli(&rig, 1);
    rig.hold("cli-claude-00000001", "T.1");
    let worker = session("cli-claude-00000001");
    let now = rig.clock.now();
    lock(&rig.host.commands).insert(
        worker.clone(),
        SessionCommand {
            command: "wait R-1".to_owned(),
            since: now,
            running: true,
        },
    );
    report_run(&rig, declared, step);
    tick(&rig);
    (rig, fake)
}

/// Replaces the worker's running `ignite run` with one that reports `step` from now on.
fn report_run(rig: &super::tests::Rig, declared: Option<u64>, step: Option<&str>) {
    let now = rig.clock.now();
    let started = lock(&rig.host.verbs)
        .get(&session("cli-claude-00000001"))
        .and_then(|verbs| verbs.first().map(|verb| verb.started))
        .unwrap_or(now);
    lock(&rig.host.verbs).insert(
        session("cli-claude-00000001"),
        vec![RunningVerb {
            verb: "run".to_owned(),
            ticket: Some(ticket_id("T.1")),
            handle: Some(Handle::new("R-1").unwrap()),
            started,
            step: step.map(|s| (s.to_owned(), now)),
            build_wait: None,
            admission_waits: Vec::new(),
            declared_s: declared,
        }],
    );
}

#[test]
fn a_detached_run_that_keeps_reporting_progress_appears_in_worker_heartbeats() {
    let (rig, fake) = waiting_on_run(Some(8 * 3600), Some("no progress reported yet"));
    let worker = session("cli-claude-00000001");
    let started = rig.clock.now();
    lock(&rig.host.commands).get_mut(&worker).unwrap().running = false;
    rig.headless_dispatch.note_turn_end(&worker, true, started);
    for game in 1..=15 {
        rig.clock.advance(STUCK_STEP_S - 60.0);
        report_run(
            &rig,
            Some(8 * 3600),
            Some(&format!("progress: game {game} of 2000")),
        );
        fake.set_check(&worker, SessionCheck::WaitingForVerb);
        tick(&rig);
        let heartbeat = rig.headless_dispatch.view().unwrap();
        assert_eq!(heartbeat[0].state, "working");
        assert_eq!(heartbeat[0].command.as_deref(), Some("run R-1"));
        assert_eq!(heartbeat[0].command_since, Some(started));
        assert!(heartbeat[0].command_running);
    }
    assert!(fake.sent().is_empty(), "messaged: {:?}", fake.sent());
    assert!(lock(&rig.host.releases).is_empty());

    lock(&rig.host.verbs).remove(&worker);
    let heartbeat = rig.headless_dispatch.view().unwrap();
    assert_eq!(heartbeat[0].state, "working");
    assert_eq!(heartbeat[0].command.as_deref(), Some("wait R-1"));
    assert!(!heartbeat[0].command_running);
}

#[test]
fn a_run_with_a_hang_limit_is_stuck_after_30_minutes_without_new_progress() {
    let (rig, fake) = waiting_on_run(Some(8 * 3600), Some("no progress reported yet"));
    rig.clock.advance(3600.0);
    report_run(&rig, Some(8 * 3600), Some("progress: game 9 of 2000"));
    tick(&rig);
    rig.clock.advance(STUCK_STEP_S - 60.0);
    tick(&rig);
    assert!(fake.sent().is_empty());
    rig.clock.advance(60.0);
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Idle);
    tick(&rig);
    let sent = fake.sent();
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0]
            .text
            .contains("\"progress: game 9 of 2000\" for 30 min"),
        "{}",
        sent[0].text
    );
    assert!(!sent[0].text.contains("--hang-limit"), "{}", sent[0].text);
    let heartbeat = rig.headless_dispatch.view().unwrap();
    assert_eq!(heartbeat[0].state, "stalled");
    assert!(heartbeat[0].command_running);
}

#[test]
fn a_run_without_a_hang_limit_is_stuck_at_45_minutes_and_told_how_to_declare_one() {
    let (rig, fake) = waiting_on_run(None, Some("progress: game 1 of 2000"));
    rig.clock.advance(STUCK_COMMAND_S - 120.0);
    report_run(&rig, None, Some("progress: game 30 of 2000"));
    tick(&rig);
    assert!(fake.sent().is_empty());
    rig.clock.advance(120.0);
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Idle);
    tick(&rig);
    let sent = fake.sent();
    assert_eq!(sent.len(), 1);
    for part in [
        "`ignite run` has run for 45 min",
        "ignite run --hang-limit",
        "IGNITE_PROGRESS_FILE",
    ] {
        assert!(
            sent[0].text.contains(part),
            "{part} missing from: {}",
            sent[0].text
        );
    }
}

#[test]
fn a_stuck_run_release_records_the_machine_handle_command_and_step() {
    let (rig, fake) = waiting_on_run(Some(8 * 3600), Some("progress: game 9 of 2000"));
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Idle);
    rig.clock.advance(STUCK_STEP_S);
    tick(&rig);
    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
    tick(&rig);
    let reasons = lock(&rig.host.release_reasons);
    assert_eq!(reasons.len(), 1);
    let (reason, cause) = &reasons[0];
    assert_eq!(*cause, ReleaseCause::TakenBack);
    for part in ["m-1", "R-1", "ignite run", "game 9 of 2000", "45 min"] {
        assert!(reason.contains(part), "{part} missing from: {reason}");
    }
    assert!(!reason.contains("Subprocess has not started"), "{reason}");
}

/// The test runs the real admission ledger with fixed machine readings.
struct AdmissionHost;

impl ignite_os::hostcpu::HostCpu for AdmissionHost {
    fn cores(&self) -> u32 {
        12
    }

    fn busy(&self) -> std::io::Result<f64> {
        Ok(0.0)
    }

    fn free_memory_mb(&self) -> std::io::Result<u64> {
        Ok(1536)
    }
}

fn admission_queue(
    clock: Arc<ignite_core::fakes::FakeClock>,
    resource: bool,
    memory_mb: Option<u64>,
) -> (Scheduler, GrantRequest) {
    let scheduler = Scheduler::new(
        Limits {
            cores: 12,
            reserved: 0,
            tip_build: 0,
            floor: Floor::default(),
            resources: BTreeMap::new(),
        },
        clock,
        Arc::new(AdmissionHost),
    );
    scheduler.sample();
    let ask = GrantRequest {
        class: Class::Agent,
        cores: 20,
        resources: if resource {
            vec!["listing-slot".to_owned()]
        } else {
            Vec::new()
        },
        memory_mb,
        shrinks: false,
        grows: false,
        cores_file: None,
        reserve: None,
        priority_ticket: None,
        urgency: None,
    };
    scheduler
        .try_acquire(&GrantRequest {
            class: Class::Batch,
            cores: 8,
            memory_mb: None,
            ..ask.clone()
        })
        .unwrap();
    if !resource && memory_mb.is_none() {
        scheduler
            .try_acquire(&GrantRequest {
                class: Class::Land,
                cores: 4,
                ..ask.clone()
            })
            .unwrap();
    }
    assert_eq!(
        scheduler
            .status()
            .classes
            .iter()
            .find(|c| c.class == Class::Agent)
            .unwrap()
            .running,
        0
    );

    (scheduler, ask)
}

#[test]
fn expiration_records_the_actual_admission_blocker_in_the_stall_and_release() {
    use crate::steps::{Kind, Steps, Work};

    let worker = session("cli-claude-00000001");
    for (step, resource, memory_mb, expected) in [
        (None, false, None, "shared core pool exhausted (12 of 12"),
        (
            Some("listing family cards"),
            false,
            None,
            "shared core pool exhausted (12 of 12",
        ),
        (
            Some("listing family cards"),
            true,
            None,
            "resource `listing-slot` at capacity",
        ),
        (
            Some("listing family cards"),
            false,
            Some(2048),
            "memory budget (1536 MiB available, 2048 MiB estimated)",
        ),
    ] {
        let (rig, fake) = waiting_on_test("wait T-1", step);
        let (scheduler, ask) = admission_queue(rig.clock.clone(), resource, memory_mb);
        let steps = Steps::new(rig.clock.clone());
        let activity = steps.begin(Kind::Verb("test".to_owned()), Work::default());
        let _entered = activity.enter();
        fake.set_check(&worker, SessionCheck::WaitingForVerb);
        // This closure first runs after the scheduler tries to grant the request. Keep it
        // queued while the fake clock takes the worker through detection and release.
        assert!(
            scheduler
                .acquire_until(&ask, &|| {
                    let waits = activity.admission_waits();
                    assert_eq!(waits.len(), 1);
                    lock(&rig.host.verbs).get_mut(&worker).unwrap()[0].admission_waits = waits;
                    rig.clock.advance(STUCK_COMMAND_S);
                    tick(&rig);
                    let saved = rig.headless_dispatch.pool.with_database(|db| {
                        ignite_store::local::pool::setting(db, "cli_dispatch_state")
                            .unwrap()
                            .unwrap()
                    });
                    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
                    let stall = saved["stalls"][worker.as_str()]["stuck"]["what"]
                        .as_str()
                        .unwrap();
                    let check = |message: &str| {
                        for part in [
                            "Subprocess has not started",
                            "20 cores for agent work (target)",
                            expected,
                        ] {
                            assert!(message.contains(part), "{part} missing from {message}");
                        }
                        if let Some(step) = step {
                            assert!(message.contains(step), "{step} missing from {message}");
                        }
                    };
                    check(stall);
                    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
                    tick(&rig);
                    let reasons = lock(&rig.host.release_reasons);
                    assert_eq!(reasons.len(), 1);
                    check(&reasons[0].0);
                    true
                })
                .is_none()
        );
        assert!(
            activity.admission_waits().is_empty(),
            "the request was withdrawn"
        );
    }
}

#[test]
fn a_stuck_command_without_a_handle_or_step_is_released() {
    let (rig, fake) = waiting_on_test("wait L-1", None);
    fake.set_check(&session("cli-claude-00000001"), SessionCheck::Idle);
    rig.clock.advance(STUCK_COMMAND_S);
    tick(&rig);
    rig.clock.advance(IDLE_AFTER_MESSAGE_S);
    tick(&rig);
    let reasons = lock(&rig.host.release_reasons);
    assert_eq!(reasons.len(), 1);
    let (reason, cause) = &reasons[0];
    assert_eq!(*cause, ReleaseCause::TakenBack);
    assert!(reason.contains("m-1"), "{reason}");
    assert!(reason.contains("ignite test"), "{reason}");
}
