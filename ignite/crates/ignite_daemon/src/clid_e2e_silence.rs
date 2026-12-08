//! End-to-end cases of a CLI that stops writing while its process stays alive. The rig's host
//! cannot list processes, so a silent turn without a result reaches the longer hang limit.

use super::*;
use program::Step::{Emit, Exit as ExitWith, Init, Result as Done, Say, Shell, Wait};
use serde_json::json;

use super::read::{HANG_ANYWAY_S, HANG_S};

fn claim_with_unfinished_work(rig: &Rig, session: &SessionId) {
    use crate::claim::{StartVerb, fakes::ticket};
    use crate::server::Verb;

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
    *lock(&rig.host.claims) = Some(world);
}

#[test]
fn cli_e2e_a_turn_that_reports_success_but_stays_alive_releases_and_saves_its_ticket() {
    let rig = Rig::new("result-with-live-child");
    rig.script(1, &[Init, Done, Shell]);
    let session = rig.begin();
    rig.wait_started(1);
    claim_with_unfinished_work(&rig, &session);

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
    let claims = lock(&rig.host.claims);
    let world = claims.as_ref().unwrap();
    let ticket = TicketId::new(TICKET).unwrap();
    assert!(!lock(&world.desk.holders).contains_key(&ticket));
    assert_eq!(lock(&world.trees.saved)[&ticket], ["unfinished.rs"]);
    let releases = lock(&world.desk.releases);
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

/// Starts a ticket whose first turn reports success and then, like Claude's CLI with a shell
/// command in the background, stays alive until that command's child ends at the turn's gate.
/// `after` is what the CLI prints once the child ends. The session's `ignite run` is running.
fn background_verb_turn(rig: &Rig, after: Vec<program::Step>) -> SessionId {
    let steps: Vec<_> = [Init, Done, Shell].into_iter().chain(after).collect();
    rig.script(1, &steps);
    let session = rig.begin();
    rig.wait_started(1);
    *lock(&rig.host.command) = Some(SessionCommand {
        command: "run just card check".to_owned(),
        since: rig.clock.now(),
        running: true,
    });
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Running);
    session
}

/// The session's `ignite run` ends now.
fn finish_verb(rig: &Rig) {
    let mut command = lock(&rig.host.command);
    let command = command.as_mut().unwrap();
    command.since = rig.clock.now();
    command.running = false;
}

#[test]
fn cli_e2e_api_credit_failure_holds_its_provider_and_saves_work_after_the_verb() {
    for (name, last) in [
        ("credit-cli-exits", ExitWith(1)),
        ("credit-cli-lingers", Shell),
    ] {
        let lingering = matches!(last, Shell);
        let mut rig = Rig::new(name);
        rig.script(
            1,
            &[
                Init,
                Emit(json!({
                    "type": "result", "subtype": "success", "is_error": true,
                    "api_error_status": 400, "api_error_origin": "first_party",
                    "api_error_type": "invalid_request_error", "terminal_reason": "api_error",
                    "result": "Credit balance is too low",
                })),
                last,
            ],
        );
        let session = rig.begin_on("claude-api", MODEL);
        if lingering {
            rig.wait_started(1);
        } else {
            rig.wait_turn(&session, 1);
        }
        claim_with_unfinished_work(&rig, &session);
        *lock(&rig.host.command) = Some(SessionCommand {
            command: "run cargo check".to_owned(),
            since: rig.clock.now(),
            running: true,
        });

        rig.daemon.step().unwrap();
        let hold = rig.daemon.held("claude-api").unwrap();
        assert_eq!(hold.reason, HoldReason::InsufficientCredits);
        assert_eq!(hold.message, "Credit balance is too low");
        assert!(rig.daemon.held("claude").is_none());
        assert!(rig.releases().is_empty());

        rig.clock.advance(73.0);
        rig.restart();
        rig.daemon.step().unwrap();
        assert!(rig.releases().is_empty());
        finish_verb(&rig);
        rig.daemon.step().unwrap();
        if lingering {
            assert_eq!(rig.daemon.check(&session), SessionCheck::Running);
            assert!(rig.releases().is_empty());
            rig.clock.advance(60.0);
            rig.daemon.step().unwrap();
            rig.wait_gate_closed(1);
            rig.wait_turn(&session, 1);
        }

        assert_eq!(
            rig.ends(),
            [TurnEnd::Hold {
                reason: HoldReason::InsufficientCredits,
                message: hold.message,
            }]
        );
        assert_eq!(rig.daemon.check(&session), SessionCheck::Gone);
        assert_eq!(rig.invocations(), 1);
        let ticket = TicketId::new(TICKET).unwrap();
        let claims = lock(&rig.host.claims);
        let world = claims.as_ref().unwrap();
        assert_eq!(lock(&world.trees.saved)[&ticket], ["unfinished.rs"]);
        let releases = lock(&world.desk.releases);
        assert!(matches!(releases.as_slice(), [release]
            if release.cause == ReleaseCause::CliHold
                && release.saved.branch == format!("ignite/{TICKET}")
                && release.note.contains("Credit balance is too low")));
    }
}

#[test]
fn cli_e2e_a_verb_ending_just_before_the_grace_check_keeps_a_turn_that_reported_success() {
    let rig = Rig::new("result-then-background-verb");
    let session = background_verb_turn(&rig, vec![Say("The card check passed.".to_owned()), Done]);
    rig.script(2, &[Init, Done]);

    // The verb runs through the whole grace period after the result and ends just before the
    // daemon looks again, before the CLI has read the verb's output.
    rig.clock.advance(73.0);
    finish_verb(&rig);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Running);
    assert!(rig.releases().is_empty());

    // The background command ends and the CLI reports what the verb found, then exits.
    rig.open_gate(1);
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    assert_eq!(rig.ends(), [TurnEnd::Clean]);
    assert!(rig.releases().is_empty());
    assert_eq!(rig.host.holders()[&session].as_str(), TICKET);
    rig.wait_turn(&session, 2);
    assert_eq!(rig.prompt(2), block_text(&TicketId::new(TICKET).unwrap()));
}

#[test]
fn cli_e2e_a_turn_that_reported_success_stays_idle_after_its_verb_ends_and_is_released() {
    let rig = Rig::new("result-then-idle-after-verb");
    let session = background_verb_turn(&rig, Vec::new());

    rig.clock.advance(73.0);
    finish_verb(&rig);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Running);

    // Nothing follows the verb's end, so the grace period runs out from there.
    rig.clock.advance(60.0);
    rig.daemon.step().unwrap();
    assert_eq!(rig.daemon.check(&session), SessionCheck::Gone);
    rig.wait_gate_closed(1);
    rig.wait_turn(&session, 1);
    assert_eq!(rig.ends(), [TurnEnd::Interrupted]);
    let releases = rig.releases();
    assert!(
        matches!(releases.as_slice(), [(ReleaseCause::TakenBack, note)]
        if note.contains("reported success"))
    );
    assert_eq!(rig.invocations(), 1);
}
