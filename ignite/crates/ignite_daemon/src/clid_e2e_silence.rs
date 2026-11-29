//! End-to-end cases of a CLI that stops writing while its process stays alive. The rig's host
//! cannot list processes, so a silent turn without a result reaches the longer hang limit.

use super::*;
use program::Step::{Init, Result as Done, Shell, Wait};

use super::read::{HANG_ANYWAY_S, HANG_S};

#[test]
fn cli_e2e_a_turn_that_reports_success_but_stays_alive_releases_and_saves_its_ticket() {
    use crate::claim::{StartVerb, fakes::ticket};
    use crate::server::Verb;

    let rig = Rig::new("result-with-live-child");
    rig.script(1, &[Init, Done, Shell]);
    let session = rig.begin();
    rig.wait_started(1);

    let world = World::new();
    let ticket = ticket(TICKET, "Worker recovery", "");
    let ticket_id = ticket.id.clone();
    world.desk.add(ticket);
    lock(&world.desk.reservations).insert(ticket_id.clone(), "c0de".to_owned());
    let reply = StartVerb(world.claims.clone()).run(
        &world.ctx,
        &world.request(
            "start",
            &[TICKET, "--reservation", "c0de"],
            "/repo",
            session.as_str(),
        ),
    );
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    world.trees.touch("tree-01", "unfinished.rs");
    let tree = world.trees.clone();
    let desk = world.desk.clone();
    *lock(&rig.host.claims) = Some(world);

    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Running);
    assert!(rig.releases().is_empty());

    // The process tree remains alive even though the provider already printed its result.
    // Ignite must recover before the one-hour fallback for a silent turn with live children.
    rig.clock.advance(60.0);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Gone);
    rig.wait_gate_closed(1);
    rig.wait_turn(&session, 1);

    assert_eq!(rig.ends(), [TurnEnd::Interrupted]);
    assert!(!rig.host.holders().contains_key(&session));
    assert!(!lock(&desk.holders).contains_key(&ticket_id));
    assert_eq!(lock(&tree.saved)[&ticket_id], ["unfinished.rs"]);
    let releases = lock(&desk.releases);
    assert!(matches!(releases.as_slice(), [release]
        if release.cause == ReleaseCause::TakenBack
            && release.saved.branch == format!("ignite/{TICKET}")
            && release.note.contains("reported success")));
    assert_eq!(rig.invocations(), 1);
}

/// Starts a ticket whose first turn prints its first line and then blocks, and has the daemon
/// look at it once, so the silence is timed from now.
fn silent_turn(rig: &Rig) -> SessionId {
    rig.script(1, &[Init, Wait, Done]);
    let session = rig.begin();
    rig.wait_started(1);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Running);
    session
}

/// The turn was ended, its ticket released, its slot freed and no other turn started.
fn assert_released(rig: &Rig, session: &SessionId) {
    rig.wait_turn(session, 1);
    assert_eq!(rig.ends(), [TurnEnd::Interrupted]);
    let releases = rig.releases();
    assert_eq!(releases.len(), 1, "{releases:?}");
    assert_eq!(releases[0].0, ReleaseCause::TakenBack);
    assert!(releases[0].1.contains("wrote nothing"), "{}", releases[0].1);
    assert!(!rig.host.holders().contains_key(session));
    assert_eq!(rig.daemon.check(session), SessionCheck::Gone);
    rig.daemon.step().unwrap();
    assert_eq!(rig.invocations(), 1, "no turn follows a hung one");
}

#[test]
fn cli_e2e_a_silent_turn_whose_process_lives_is_ended_and_its_ticket_released() {
    let rig = Rig::new("silent");
    let session = silent_turn(&rig);

    // The process list cannot be read, so the shorter limit leaves the turn alone.
    rig.clock.advance(HANG_S);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Running);
    assert!(rig.releases().is_empty());

    rig.clock.advance(HANG_ANYWAY_S - HANG_S);
    rig.daemon.step().unwrap();
    assert_released(&rig, &session);
}

#[test]
fn cli_e2e_a_usage_hold_does_not_keep_a_silent_turn_or_its_ticket() {
    let rig = Rig::new("silent-hold");
    let session = silent_turn(&rig);
    rig.effects.hold(
        "claude",
        HoldReason::PlanLimit,
        "the five-hour window is used up",
        None,
    );
    assert!(rig.daemon.held("claude").is_some());

    rig.clock.advance(HANG_ANYWAY_S);
    rig.daemon.step().unwrap();
    assert!(rig.daemon.held("claude").is_some());
    assert_released(&rig, &session);

    // The hold lifts later with no slot of the session left to resume.
    assert_eq!(rig.health.end_hold("claude", rig.clock.now()).unwrap(), 0);
    rig.daemon.step().unwrap();
    assert_eq!(rig.invocations(), 1);
}

#[test]
fn cli_e2e_a_silent_turn_is_ended_once_a_hold_that_lifted_and_the_limit_have_passed() {
    let rig = Rig::new("silent-lifted");
    let session = silent_turn(&rig);
    rig.effects.hold(
        "claude",
        HoldReason::PlanLimit,
        "the five-hour window is used up",
        None,
    );
    rig.clock.advance(HANG_S);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Running);

    rig.health.end_hold("claude", rig.clock.now()).unwrap();
    assert!(rig.daemon.held("claude").is_none());
    rig.clock.advance(HANG_ANYWAY_S - HANG_S);
    rig.daemon.step().unwrap();
    assert_released(&rig, &session);
}
