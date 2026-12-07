//! How the cloud launcher follows a claimed Codex thread's turn: a running turn's two hours,
//! with or without a start time from the native client, and the progress reports of an attached
//! `ignite` verb, over the rig of `cloud_launch_codex_tests.rs`.

use super::codex_tests::Rig;
use super::tests::START;
use super::*;

fn at(seconds: f64) -> Timestamp {
    Timestamp::from_millis(START).plus_seconds(seconds)
}

/// The turn that runs the ticket prompt, as the native client reports it: running since
/// `seconds` after the launch.
fn running_since(seconds: f64) -> CodexTurn {
    CodexTurn::Running {
        started_at: Some(at(seconds)),
    }
}

/// A claimed thread whose shell waits on an attached command posts no transcript. While the
/// native client reports its turn running, it outlives the 30 minutes of silence that wake a
/// Claude session, however often the status is read, until two hours after the turn's
/// provider-reported start. Then the silence rules apply: one wake message, and the ticket back
/// 30 minutes later.
#[test]
fn a_running_turn_holds_its_claim_for_two_hours_from_its_start() {
    let rig = Rig::new("running");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    *lock(&rig.codex.turn) = Some(running_since(5.0));
    // Rounds every 15 minutes read the status again and again.
    while rig.clock.now() < at(5.0 + 7200.0 - 900.0) {
        rig.clock.advance(900.0);
        rig.launcher.round().unwrap();
    }
    assert_eq!(rig.tried().len(), 1, "no wake message within the window");
    assert!(rig.released().is_empty(), "the claim is kept");
    rig.clock.set(at(5.0 + 7200.0));
    rig.launcher.round().unwrap();
    let tried = rig.tried();
    assert_eq!(tried.len(), 2, "the wake message at the window's end");
    assert!(tried[1].2.contains("attached command"), "{}", tried[1].2);
    rig.clock.advance(1800.0);
    rig.launcher.round().unwrap();
    let released = rig.released();
    assert_eq!(released.len(), 1, "taken back 30 minutes after the wake");
    assert!(
        released[0].reason.contains("wake"),
        "{}",
        released[0].reason
    );
}

/// Without a running turn whose start the launcher can trust, a claimed thread is woken after
/// 30 minutes of silence, as a Claude session is: an idle or completed turn, a running turn
/// that started over two hours ago, and a status that cannot be read.
#[test]
fn a_thread_with_no_fresh_running_turn_follows_the_silence_rules() {
    let cases: [(&str, Option<CodexTurn>, bool); 4] = [
        ("idle", Some(CodexTurn::Idle), false),
        (
            "completed",
            Some(CodexTurn::Completed { summary: None }),
            false,
        ),
        ("stale", Some(running_since(-7200.0)), false),
        ("unread", Some(running_since(5.0)), true),
    ];
    for (name, turn, status_fails) in cases {
        let rig = Rig::new(name);
        rig.reserve();
        rig.launcher.round().unwrap();
        rig.open();
        *lock(&rig.codex.turn) = turn;
        *lock(&rig.codex.status_fails) = status_fails;
        rig.clock.set(at(60.0 + 1799.0));
        rig.launcher.round().unwrap();
        assert_eq!(rig.tried().len(), 1, "{name}: not woken before 30 minutes");
        rig.clock.set(at(60.0 + 1800.0));
        rig.launcher.round().unwrap();
        assert_eq!(rig.tried().len(), 2, "{name}: woken after 30 minutes");
        rig.clock.advance(1800.0);
        rig.launcher.round().unwrap();
        assert_eq!(rig.released().len(), 1, "{name}: given back");
    }
}

/// The hub's view of the claimed thread now holds a progress report from an attached verb at
/// `at`.
fn report_progress(rig: &Rig, at: Timestamp) {
    lock(&rig.hub.status).sessions[0].last_progress = Some(at);
}

/// Codex Cloud reported no start for running turns on 2026-12-07. Such a turn holds its claim
/// for two hours from the round that first saw it running. That moment is saved in the state
/// file, so later reads and a restarted launcher never move it.
#[test]
fn a_running_turn_with_no_reported_start_holds_its_claim_from_when_it_was_first_seen() {
    let rig = Rig::new("unstamped");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    *lock(&rig.codex.turn) = Some(CodexTurn::Running { started_at: None });
    rig.clock.set(at(300.0));
    rig.launcher.round().unwrap();
    assert_eq!(rig.launcher.followed()[0].running_seen_at, Some(at(300.0)));
    let rig = rig.restarted();
    rig.clock.set(at(300.0));
    while rig.clock.now() < at(300.0 + 7200.0 - 900.0) {
        rig.clock.advance(900.0);
        rig.launcher.round().unwrap();
    }
    assert_eq!(rig.tried().len(), 1, "no wake message within the window");
    assert_eq!(rig.launcher.followed()[0].running_seen_at, Some(at(300.0)));
    rig.clock.set(at(300.0 + 7200.0));
    rig.launcher.round().unwrap();
    assert_eq!(rig.tried().len(), 2, "the wake message at the window's end");
    rig.clock.advance(1800.0);
    rig.launcher.round().unwrap();
    assert_eq!(
        rig.released().len(),
        1,
        "taken back 30 minutes after the wake"
    );
}

/// A turn seen idle between two running reads is a new turn, whose window starts when it is
/// seen running again; a status that cannot be read keeps the saved start.
#[test]
fn a_turn_seen_not_running_clears_its_first_sighting_and_an_unread_status_keeps_it() {
    let rig = Rig::new("sighting");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    let running = CodexTurn::Running { started_at: None };
    *lock(&rig.codex.turn) = Some(running.clone());
    rig.clock.set(at(120.0));
    rig.launcher.round().unwrap();
    *lock(&rig.codex.status_fails) = true;
    rig.clock.set(at(240.0));
    rig.launcher.round().unwrap();
    assert_eq!(rig.launcher.followed()[0].running_seen_at, Some(at(120.0)));
    *lock(&rig.codex.status_fails) = false;
    *lock(&rig.codex.turn) = Some(CodexTurn::Idle);
    rig.clock.set(at(360.0));
    rig.launcher.round().unwrap();
    assert_eq!(rig.launcher.followed()[0].running_seen_at, None);
    *lock(&rig.codex.turn) = Some(running);
    rig.clock.set(at(480.0));
    rig.launcher.round().unwrap();
    assert_eq!(rig.launcher.followed()[0].running_seen_at, Some(at(480.0)));
}

/// A landing that is still running after its turn's two hours, as on 2026-12-07, keeps its
/// claim while its verb reports progress. When the reports stop, as when the verb ended or its
/// container died, the silence rules wake the thread 30 minutes after the last one and give
/// the ticket back 30 minutes after that.
#[test]
fn an_attached_verb_reporting_progress_holds_its_claim_past_two_hours_until_it_goes_stale() {
    let rig = Rig::new("progress");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    *lock(&rig.codex.turn) = Some(running_since(5.0));
    // Rounds every 15 minutes, with a report from the verb five minutes before each.
    while rig.clock.now() < at(5.0 + 7200.0 + 3600.0) {
        rig.clock.advance(900.0);
        report_progress(&rig, rig.clock.now().plus_seconds(-300.0));
        rig.launcher.round().unwrap();
    }
    assert_eq!(
        rig.tried().len(),
        1,
        "no wake message while the verb reports"
    );
    assert!(
        rig.released().is_empty(),
        "the claim is kept past two hours"
    );
    let last = rig.clock.now().plus_seconds(-300.0);
    rig.clock.set(last.plus_seconds(1799.0));
    rig.launcher.round().unwrap();
    assert_eq!(
        rig.tried().len(),
        1,
        "a report under 30 minutes old wakes nothing"
    );
    rig.clock.set(last.plus_seconds(1800.0));
    rig.launcher.round().unwrap();
    assert_eq!(rig.tried().len(), 2, "a stale report: the wake message");
    rig.clock.set(last.plus_seconds(3600.0));
    rig.launcher.round().unwrap();
    let released = rig.released();
    assert_eq!(released.len(), 1, "taken back 30 minutes after the wake");
    assert!(
        released[0].reason.contains("wake"),
        "{}",
        released[0].reason
    );
}
