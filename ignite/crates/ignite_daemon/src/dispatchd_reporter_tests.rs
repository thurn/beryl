//! The daemon's justiciar: crash records and stuck loops reported to the hub, a justiciar
//! prompt handed to a local worker while the hub is down, and `ignite justiciar`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ignite_core::fakes::FakeClock;
use ignite_core::protocol::client::Exit;
use ignite_core::protocol::hub::JusticiarRecovery;
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;

use super::tests::{Rig, request, rig};
use crate::crash::{self, CrashRecord};
use crate::justiciar::{HUB_DOWN_S, JusticiarVerb, Reporter};
use crate::loop_health::LoopHealth;
use crate::server::Verb;

fn home(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-justiciar-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn reporter(rig: &Rig, home: &Path) -> (Reporter, LoopHealth) {
    let health = LoopHealth::new(rig.clock.clone());
    (reporter_with_health(rig, home, health.clone()), health)
}

fn reporter_with_health(rig: &Rig, home: &Path, health: LoopHealth) -> Reporter {
    Reporter::new(
        home.to_path_buf(),
        "jarvis".to_owned(),
        "abc1234".to_owned(),
        health,
        rig.headless_dispatch.clone(),
    )
    // Only the state volume tests supply disk measurements. A developer's nearly full
    // disk would otherwise add a second report to the crash and loop tests.
    .with_disk_space(Box::new(|_| None))
    .with_notify(Box::new(|_, _| {}))
}

fn panic_record() -> CrashRecord {
    CrashRecord {
        at: "2026-11-18T01:00:00Z".to_owned(),
        commit: "abc1234".to_owned(),
        thread: "ignite-tip".to_owned(),
        message: "index out of bounds".to_owned(),
        location: "src/tip.rs:12".to_owned(),
        backtrace: "0: frame".to_owned(),
    }
}

#[test]
fn a_crash_record_is_reported_once_and_marked() {
    let rig = rig(&[]);
    let home = home("crash");
    crash::write(&home, &panic_record()).unwrap();
    let (reporter, _) = reporter(&rig, &home);
    reporter.tick(&rig.ctx, true);
    reporter.tick(&rig.ctx, true);
    let reports = rig.hub.justiciar_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].subject, "crash:ignite-tip:src/tip.rs:12");
    assert!(!reports[0].on_machine);
    assert!(reports[0].details.contains("index out of bounds"));
    assert!(crash::pending(&home).is_empty());
}

#[test]
fn a_crash_record_waits_while_the_hub_is_down() {
    let rig = rig(&[]);
    let home = home("crash-down");
    crash::write(&home, &panic_record()).unwrap();
    let (reporter, _) = reporter(&rig, &home);
    rig.hub.set_unreachable(true);
    reporter.tick(&rig.ctx, true);
    assert_eq!(crash::pending(&home).len(), 1);
    rig.hub.set_unreachable(false);
    reporter.tick(&rig.ctx, true);
    assert!(crash::pending(&home).is_empty());
}

#[test]
fn a_stuck_loop_is_reported_once_for_this_machine() {
    let rig = rig(&[]);
    let home = home("loop");
    let (reporter, health) = reporter(&rig, &home);
    let _ticker = health.register("sender", Duration::from_secs(600));
    rig.clock.advance(601.0);
    reporter.tick(&rig.ctx, true);
    rig.clock.advance(60.0);
    reporter.tick(&rig.ctx, true);
    let reports = rig.hub.justiciar_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].subject, "loop:sender");
    assert!(reports[0].on_machine);
}

#[test]
fn host_sleep_does_not_make_a_loop_stuck_or_slow() {
    let rig = rig(&[]);
    let awake = Arc::new(FakeClock::new(Timestamp::EPOCH));
    let health = LoopHealth::with_awake_clock(rig.clock.clone(), awake.clone());
    let reporter = reporter_with_health(&rig, &home("loop-sleep"), health.clone());
    let ticker = health.register("ignite-main", Duration::from_mins(10));

    rig.clock.advance(901.0);
    reporter.tick(&rig.ctx, true);
    assert!(rig.hub.justiciar_reports().is_empty());

    ticker.round(|| {
        rig.clock.advance(901.0);
        reporter.tick(&rig.ctx, true);
        Ok(())
    });
    assert!(rig.hub.justiciar_reports().is_empty());
    assert!(health.reports()[0].last_slow_round.is_none());

    awake.advance(601.0);
    rig.clock.advance(601.0);
    reporter.tick(&rig.ctx, true);
    let reports = rig.hub.justiciar_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].subject, "loop:ignite-main");

    rig.clock.advance(1.0);
    ticker.round(|| Ok(()));
    reporter.tick(&rig.ctx, true);
    assert_eq!(
        rig.hub.justiciar_recoveries()[0].recovery,
        JusticiarRecovery::LoopRound {
            finished_at: rig.clock.now()
        },
    );
}

#[test]
fn a_successful_loop_round_reports_recovery_even_after_a_daemon_restart() {
    let rig = rig(&[]);
    let home = home("loop-recovery");
    let (before, health) = reporter(&rig, &home);
    let _ticker = health.register("mirror", Duration::from_secs(600));
    rig.clock.advance(601.0);
    before.tick(&rig.ctx, true);
    assert_eq!(rig.hub.justiciar_reports().len(), 1);

    let (after, health) = reporter(&rig, &home);
    let ticker = health.register("mirror", Duration::from_secs(600));
    ticker.round(|| Err::<(), _>("mirror failed".to_owned()));
    after.tick(&rig.ctx, true);
    assert!(rig.hub.justiciar_recoveries().is_empty());

    rig.clock.advance(10.0);
    ticker.round(|| Ok(()));
    rig.hub.set_unreachable(true);
    after.tick(&rig.ctx, true);
    assert!(rig.hub.justiciar_recoveries().is_empty());
    rig.hub.set_unreachable(false);
    after.tick(&rig.ctx, true);
    after.tick(&rig.ctx, true);
    let recoveries = rig.hub.justiciar_recoveries();
    assert_eq!(recoveries.len(), 1);
    assert_eq!(recoveries[0].subject, "loop:mirror");
    assert_eq!(
        recoveries[0].recovery,
        JusticiarRecovery::LoopRound {
            finished_at: rig.clock.now()
        },
    );
}

#[test]
fn main_loop_reports_the_ref_while_git_waits_for_a_fetch() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use crate::main::main_round;
    use crate::trees::tests::{Fixture, git};

    let rig = rig(&[]);
    let home = home("main-fetch");
    let (reporter, health) = reporter(&rig, &home);
    let ticker = health.register("ignite-main", Duration::from_mins(10));
    let fixture = Fixture::new(0, 1);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let remote = format!("http://{}", listener.local_addr().unwrap());
    git(&fixture.repo, &["remote", "set-url", "origin", &remote]);
    git(&fixture.repo, &["config", "remote.origin.proxy", ""]);

    std::thread::scope(|scope| {
        let round = scope.spawn(|| {
            ticker.round(|| {
                main_round(&fixture.trees, || {
                    let status = &health.lines()[0];
                    assert!(status.contains("reloading the check manifests"), "{status}");
                    let problem = &health.problems()[0];
                    assert!(
                        problem.contains("reloading the check manifests"),
                        "{problem}"
                    );
                    Ok(false)
                })
            })
        });

        let (connection, _) = listener.accept().unwrap();
        drop(listener);
        let mut request = BufReader::new(connection);
        let mut line = String::new();
        request.read_line(&mut line).unwrap();
        assert!(line.starts_with("GET /info/refs"), "{line}");
        loop {
            line.clear();
            if request.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
        }

        rig.clock.advance(601.0);
        let status = health.lines();
        reporter.tick(&rig.ctx, true);
        let reports = rig.hub.justiciar_reports();

        // A plain list of refs suffices because the checkout already has the advertised commit.
        let refs = format!("{}\trefs/heads/main\n", fixture.tip());
        write!(
            request.get_mut(),
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{refs}",
            refs.len()
        )
        .unwrap();
        drop(request);

        let step = "fetching refs/heads/main from origin for the main checkout";
        assert!(status[0].contains(step), "{status:?}");
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert_eq!(reports[0].subject, "loop:ignite-main");
        assert!(reports[0].details.contains(step), "{reports:?}");
        assert_eq!(round.join().unwrap(), Some(()), "{:?}", health.reports());
    });
}

/// On 2026-11-20 cygnus filed a P0 justiciar ticket because its idle loop had waited ten
/// minutes in the scheduler's queue for 12 cores while a tip round and an agent's build held all
/// 18. That is how idle work is meant to behave, so a round waiting for cores is not reported;
/// the same round is reported once it has been stuck on anything else for the stall time. The
/// time it waited for cores does not count towards that: cygnus reported its idle round stuck
/// three minutes into a build that had waited 25 minutes for cores.
#[test]
fn a_loop_waiting_for_cores_is_not_reported_until_it_waits_on_something_else() {
    use std::sync::{Arc, Barrier};

    let rig = rig(&[]);
    let home = home("loop-cores");
    let (reporter, health) = reporter(&rig, &home);
    let idle = health.register("ignite-idle", Duration::from_secs(600));
    let barriers: Vec<Arc<Barrier>> = (0..4).map(|_| Arc::new(Barrier::new(2))).collect();
    let round = {
        let barriers = barriers.clone();
        std::thread::spawn(move || {
            idle.round(|| {
                crate::steps::step("building cli in tree-01");
                let cores = crate::steps::waiting_for_cores("12 cores for idle work");
                barriers[0].wait();
                barriers[1].wait();
                drop(cores);
                let _lease = crate::steps::waiting("the tree-01 lease");
                barriers[2].wait();
                barriers[3].wait();
                Ok::<_, String>(())
            })
        })
    };
    barriers[0].wait();
    rig.clock.advance(601.0);
    reporter.tick(&rig.ctx, true);
    assert!(rig.hub.justiciar_reports().is_empty());
    barriers[1].wait();
    barriers[2].wait();
    rig.clock.advance(599.0);
    reporter.tick(&rig.ctx, true);
    assert!(rig.hub.justiciar_reports().is_empty());
    rig.clock.advance(2.0);
    reporter.tick(&rig.ctx, true);
    barriers[3].wait();
    round.join().unwrap();
    let reports = rig.hub.justiciar_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].subject, "loop:ignite-idle");
}

#[test]
fn consecutive_unreachable_loop_errors_are_not_reported_but_local_errors_and_stalls_are() {
    use crate::loop_health::MAX_CONSECUTIVE_ERRORS;

    let rig = rig(&[]);
    let home = home("loop-unreachable");
    let (reporter, health) = reporter(&rig, &home);
    let main = health.register("ignite-main", Duration::from_secs(600));
    let delegates = health.register("ignite-delegates", Duration::from_secs(600));

    for _ in 0..MAX_CONSECUTIVE_ERRORS {
        main.round(|| {
            Err::<(), _>(
                "main checkout not fast-forwarded: unreachable: ssh: connect timed out".to_owned(),
            )
        });
        delegates.round(|| {
            Err::<(), _>(
                "delegated command not run: unreachable: the hub at https://hub: timeout"
                    .to_owned(),
            )
        });
        rig.clock.advance(10.0);
    }
    // `doctor` still sees the consecutive failures, while the reporter holds back P0 tickets.
    assert_eq!(health.problems().len(), 2);
    reporter.tick(&rig.ctx, true);
    assert!(rig.hub.justiciar_reports().is_empty());

    // A non-unreachable error is still reported.
    main.round(|| {
        Err::<(), _>("main checkout not fast-forwarded: not found: remote ref missing".to_owned())
    });
    reporter.tick(&rig.ctx, true);
    let reports = rig.hub.justiciar_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].subject, "loop:ignite-main");

    // A stalled loop is still reported even if its last recorded error was unreachable.
    rig.clock.advance(601.0);
    reporter.tick(&rig.ctx, true);
    let reports = rig.hub.justiciar_reports();
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert_eq!(reports[1].subject, "loop:ignite-delegates");
}

#[test]
fn a_hub_down_for_fifteen_minutes_gets_one_local_justiciar() {
    let rig = rig(&[]);
    let fake = super::cli_tests::cli(&rig, 1);
    let home = home("hub-down");
    let (reporter, _) = reporter(&rig, &home);
    reporter.tick(&rig.ctx, false);
    rig.clock.advance(HUB_DOWN_S - 1.0);
    reporter.tick(&rig.ctx, false);
    assert!(fake.justiciars().is_empty());
    rig.clock.advance(1.0);
    reporter.tick(&rig.ctx, false);
    reporter.tick(&rig.ctx, false);
    assert_eq!(fake.justiciars().len(), 1);
    assert!(fake.justiciars()[0].prompt.contains("has not answered"));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_hub_outage_posts_one_notification_and_the_next_outage_another() {
    let rig = rig(&[]);
    let _fake = super::cli_tests::cli(&rig, 1);
    let home = home("hub-down-notify");
    let posted = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = posted.clone();
    let (reporter, _) = reporter(&rig, &home);
    let reporter = reporter.with_notify(Box::new(move |title, text| {
        sink.lock().unwrap().push(format!("{title}: {text}"));
    }));
    reporter.tick(&rig.ctx, false);
    rig.clock.advance(HUB_DOWN_S - 1.0);
    reporter.tick(&rig.ctx, false);
    assert!(posted.lock().unwrap().is_empty());
    rig.clock.advance(1.0);
    reporter.tick(&rig.ctx, false);
    rig.clock.advance(HUB_DOWN_S);
    reporter.tick(&rig.ctx, false);
    {
        let posted = posted.lock().unwrap();
        assert_eq!(posted.len(), 1, "{posted:?}");
        assert!(posted[0].starts_with("Ignite hub unreachable: jarvis has not reached the hub"));
    }
    reporter.tick(&rig.ctx, true);
    reporter.tick(&rig.ctx, false);
    rig.clock.advance(HUB_DOWN_S);
    reporter.tick(&rig.ctx, false);
    assert_eq!(posted.lock().unwrap().len(), 2);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn asking_for_a_justiciar_files_it_and_keeps_it_while_the_hub_is_down() {
    let rig = rig(&[]);
    let fake = super::cli_tests::cli(&rig, 1);
    let home = home("verb");
    let verb = JusticiarVerb {
        home: home.clone(),
        host: "jarvis".to_owned(),
        headless_dispatch: rig.headless_dispatch.clone(),
    };
    let ask = request(
        "justiciar",
        &["the remote rejects every push"],
        Some("local_w9"),
    );
    let reply = verb.run(&rig.ctx, &ask);
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(rig.hub.justiciar_reports()[0].subject, "request:local_w9");

    rig.hub.set_unreachable(true);
    let reply = verb.run(&rig.ctx, &ask);
    assert_eq!(reply.exit, Exit::Unreachable, "{}", reply.text);
    assert_eq!(fake.justiciars().len(), 1);
    rig.hub.set_unreachable(false);
    let (reporter, _) = reporter(&rig, &home);
    reporter.tick(&rig.ctx, true);
    assert_eq!(rig.hub.justiciar_reports().len(), 2);
    assert!(!home.join("justiciar-request.json").exists());
}

#[test]
fn sender_recovery_round_does_not_report_itself_as_stuck() {
    let rig = rig(&[]);
    let home = home("sender-recovery");
    let (reporter, health) = reporter(&rig, &home);
    let sender = health.register("ignite-sender", Duration::from_mins(10));
    let mirror = health.register("ignite-mirror", Duration::from_mins(10));

    for _ in 0..crate::loop_health::MAX_CONSECUTIVE_ERRORS {
        crate::main::machine_state::run_sender_round(&sender, &rig.ctx, &reporter, || {
            Err("outbox not sent: unreachable".to_owned())
        });
        mirror.round(|| Err::<(), _>("mirror failed".to_owned()));
        rig.clock.advance(10.0);
    }
    assert!(rig.hub.justiciar_reports().is_empty());

    // The first round where the hub answers resets ignite-sender's error counter before fault
    // reporting inspects the loops, so ignite-sender clears itself instead of filing a fault,
    // while another loop that is still failing is still reported.
    crate::main::machine_state::run_sender_round(&sender, &rig.ctx, &reporter, || Ok(()));
    let reports = rig.hub.justiciar_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].subject, "loop:ignite-mirror");
    assert_eq!(
        health
            .reports()
            .into_iter()
            .find(|report| report.name == "ignite-sender")
            .unwrap()
            .consecutive_errors,
        0
    );
    assert!(
        rig.hub
            .justiciar_recoveries()
            .iter()
            .any(|recovery| recovery.subject == "loop:ignite-sender")
    );
    std::fs::remove_dir_all(home).unwrap();
}

/// A reporter whose Ignite home reports `available` bytes free of a 80 GiB volume.
fn reporter_with_state_space(rig: &Rig, home: &Path, available: Arc<Mutex<u64>>) -> Reporter {
    let (reporter, _) = reporter(rig, home);
    reporter.with_disk_space(Box::new(move |_| {
        Some(ignite_os::system::DiskSpace {
            total: 80 << 30,
            available: *available.lock().unwrap(),
        })
    }))
}

#[test]
fn a_low_state_volume_files_one_fault_naming_the_largest_folders() {
    let rig = rig(&[]);
    let home = home("state-volume");
    std::fs::create_dir_all(home.join("runs")).unwrap();
    std::fs::create_dir_all(home.join("hub")).unwrap();
    std::fs::write(home.join("runs/log"), vec![0; 500]).unwrap();
    std::fs::write(home.join("hub/hub.db"), vec![0; 100]).unwrap();
    // jarvis on 2026-12-11: 100 MiB available on an 80 GiB volume.
    let available = Arc::new(Mutex::new(100 << 20));
    let reporter = reporter_with_state_space(&rig, &home, available.clone());
    reporter.tick(&rig.ctx, true);
    reporter.tick(&rig.ctx, true);
    let reports = rig.hub.justiciar_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].subject, "state-volume");
    assert!(reports[0].on_machine);
    let details = &reports[0].details;
    assert!(
        details.contains("0.10 GiB available of 80.0 GiB"),
        "{details}"
    );
    assert!(
        details.find("`runs`").unwrap() < details.find("`hub`").unwrap(),
        "{details}"
    );
}

#[test]
fn a_state_volume_with_room_files_nothing_and_a_new_shortage_files_again() {
    let rig = rig(&[]);
    let home = home("state-volume-room");
    let available = Arc::new(Mutex::new(40_u64 << 30));
    let reporter = reporter_with_state_space(&rig, &home, available.clone());
    reporter.tick(&rig.ctx, true);
    assert!(rig.hub.justiciar_reports().is_empty());
    *available.lock().unwrap() = 1 << 30;
    reporter.tick(&rig.ctx, true);
    assert_eq!(rig.hub.justiciar_reports().len(), 1);
    *available.lock().unwrap() = 40_u64 << 30;
    reporter.tick(&rig.ctx, true);
    *available.lock().unwrap() = 1 << 30;
    reporter.tick(&rig.ctx, true);
    assert_eq!(rig.hub.justiciar_reports().len(), 2);
}
