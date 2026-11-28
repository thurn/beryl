//! End-to-end cases of a message to a CLI worker whose turn is running: an urgent one
//! (`ignite tell --now`) ends the turn, and a turn that resumes after any interruption opens
//! with the waiting messages before the note about the interruption.

use super::messages::Delivery;
use super::*;
use program::Step::{Init, Result as Done, Say, Shell, Wait};

/// The text a worker receives for an urgent tell about the rig's ticket.
const ORDER: &str = "Urgent order about T.1, sent with `ignite tell --now`. Do this before \
                     anything else: stop and land what you have.";

/// A worker in the middle of a plain shell command, with no `ignite` verb running, is the
/// case `ignite tell --now` once missed. The order ends the turn's processes, the shell command
/// with them, and the next turn opens with it.
#[test]
fn cli_e2e_tell_now_ends_a_turn_running_a_shell_command_and_the_next_prompt_opens_with_it() {
    let rig = Rig::new("tell");
    rig.script(
        1,
        &[Init, Say("running the tests".to_owned()), Shell, Done],
    );
    let session = rig.begin();
    // The shell command has reached the gate, so the turn is inside it.
    rig.wait_started(1);
    let delivered = rig.daemon.message(&session, ORDER, true).unwrap();
    assert_eq!(delivered, Delivery::TurnEnded);
    rig.wait_gate_closed(1);
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);

    assert_eq!(rig.ends(), vec![TurnEnd::Interrupted]);
    assert_eq!(rig.invocations(), 2);
    let prompt = rig.prompt(2);
    assert!(prompt.starts_with(ORDER), "{prompt}");
    assert_eq!(prompt.matches(ORDER).count(), 1, "{prompt}");
    let conn = Rig::open(&rig.home);
    assert!(
        store::undelivered(&conn, session.as_str())
            .unwrap()
            .is_empty()
    );
}

/// A turn ended from outside (as by hand, with `SIGTERM`) while a message waits resumes with
/// the message first, so "continue" in the note after it does not bury it.
#[test]
fn cli_e2e_a_turn_killed_from_outside_resumes_with_the_waiting_message_first() {
    let rig = Rig::new("killed-told");
    rig.script(1, &[Init, Wait]);
    let session = rig.begin();
    rig.wait_started(1);
    let text = "Message about T.1: rebase before you land.";
    let delivered = rig.daemon.message(&session, text, false).unwrap();
    assert_eq!(delivered, Delivery::Queued);
    find_run(&rig.home, &session, 1).unwrap().end().unwrap();
    rig.wait_turn(&session, 1);
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);

    assert_eq!(rig.ends(), vec![TurnEnd::Interrupted]);
    assert_eq!(rig.prompt(2), format!("{text}\n\n{INTERRUPTED_TEXT}"));
}

/// An urgent message that reaches a turn which has ended but not yet been followed is queued,
/// and the next turn still opens with it.
#[test]
fn cli_e2e_an_order_queued_after_an_outside_kill_opens_the_resumed_turn() {
    let rig = Rig::new("killed-ordered");
    rig.script(1, &[Init, Wait]);
    let session = rig.begin();
    rig.wait_started(1);
    find_run(&rig.home, &session, 1).unwrap().end().unwrap();
    rig.wait_turn(&session, 1);
    rig.daemon.message(&session, ORDER, true).unwrap();
    rig.daemon.step().unwrap();
    rig.wait_turn(&session, 2);

    assert_eq!(rig.ends(), vec![TurnEnd::Interrupted]);
    assert_eq!(rig.prompt(2), format!("{ORDER}\n\n{INTERRUPTED_TEXT}"));
}
