//! "Choose for me": `SessionCommand::Delegate` has the AI answer the viewer's open decision.
//! At a decision that is not a priority (the opening hand's) and at a priority, it closes the
//! decision and the game goes on to the viewer's next one; `Undo` takes the answer back, as it
//! takes back one the player chose; and a decision that is not the viewer's open one is refused.

use app_client::Input;
use app_client::command::{Reply, SessionCommand};
use vellum_client::session::Session;
use vellum_client::sync::SyncSession;
use vellum_protocol::ipc::ChooseRequest;
use vellum_protocol::protocol::{DecisionId, DecisionView, Kind, Status};
use vellum_session::{CandidateIndex, SessionError};

/// The decision the latest view queued since the last `take` asks the viewer to make, if any.
fn open(session: &mut SyncSession) -> Option<DecisionView> {
    session
        .take()
        .into_iter()
        .rev()
        .find_map(|input| match input {
            Input::Update(update) => match update.view.status {
                Status::Deciding { decision } => Some(decision),
                _ => None,
            },
            _ => None,
        })
}

/// Sends `command` and returns its reply, keeping the views it emitted for `open`.
fn run(session: &mut SyncSession, command: SessionCommand) -> (Reply, Option<DecisionView>) {
    session.send(command);
    let inputs = session.take();
    let reply = inputs
        .iter()
        .rev()
        .find_map(|input| match input {
            Input::Reply(reply) => Some(reply.clone()),
            _ => None,
        })
        .expect("every command is replied to");
    let decision = inputs.into_iter().rev().find_map(|input| match input {
        Input::Update(update) => match update.view.status {
            Status::Deciding { decision } => Some(decision),
            _ => None,
        },
        _ => None,
    });
    (reply, decision)
}

fn refusal(reply: &Reply) -> Option<&SessionError> {
    match reply {
        Reply::DecisionAction { result, .. } => result.as_ref().err(),
        other => panic!("a delegation is answered as a decision action, not {other:?}"),
    }
}

/// Delegates `decision` and checks that it closed and the game went on to another decision of
/// the viewer's, which `Undo` then takes back to `decision`'s kind. Returns the decision the
/// delegation led to, asked again after the undo was taken back by delegating once more.
fn delegate_and_undo(session: &mut SyncSession, decision: &DecisionView) -> DecisionView {
    let before = session.progress().expect("the game is in progress");
    let (reply, next) = run(session, SessionCommand::Delegate(decision.id));
    assert_eq!(refusal(&reply), None, "the delegation is taken");
    let next = next.expect("the game goes on to the viewer's next decision");
    assert_ne!(next.id, decision.id, "the delegated decision is closed");
    let after = session.progress().expect("the game is still in progress");
    assert!(after.decisions > before.decisions, "the answer is recorded");

    let (reply, again) = run(session, SessionCommand::Undo(next.id));
    assert_eq!(refusal(&reply), None, "the delegated answer can be undone");
    let again = again.expect("the undo asks the delegated decision again");
    assert_eq!(
        again.kind, decision.kind,
        "the undo goes back to the delegated decision"
    );
    assert_eq!(
        session.progress().map(|p| p.state),
        Some(before.state),
        "the undo restores the position the delegation answered"
    );

    let (reply, next) = run(session, SessionCommand::Delegate(again.id));
    assert_eq!(
        refusal(&reply),
        None,
        "the decision asked again can be delegated"
    );
    next.expect("the game goes on again")
}

#[test]
fn delegating_answers_the_open_decision_and_undo_takes_it_back() {
    let mut session = SyncSession::new("dimir-hogaak", "greedy", 7).expect("the deck is known");
    let first = open(&mut session).expect("the game starts with a decision of the viewer's");
    assert_ne!(
        first.kind,
        Kind::Priority,
        "the game starts at the opening hand"
    );
    let mut decision = delegate_and_undo(&mut session, &first);

    // Answer with the first candidate up to a priority, then delegate that.
    for _ in 0..50 {
        if decision.kind == Kind::Priority {
            break;
        }
        let (_, next) = run(
            &mut session,
            SessionCommand::Choose(ChooseRequest {
                decision: decision.id,
                index: CandidateIndex(0),
                continuation: None,
            }),
        );
        decision = next.expect("the game goes on to the viewer's next decision");
    }
    assert_eq!(
        decision.kind,
        Kind::Priority,
        "the viewer reaches a priority"
    );
    delegate_and_undo(&mut session, &decision);
}

#[test]
fn delegating_a_decision_that_is_not_the_open_one_is_refused() {
    let mut session = SyncSession::new("dimir-hogaak", "greedy", 7).expect("the deck is known");
    let first = open(&mut session).expect("the game starts with a decision of the viewer's");
    let (reply, next) = run(&mut session, SessionCommand::Delegate(first.id));
    assert_eq!(refusal(&reply), None);
    let next = next.expect("the game goes on");

    // The decision just answered is closed.
    let (reply, _) = run(&mut session, SessionCommand::Delegate(first.id));
    assert!(
        matches!(refusal(&reply), Some(SessionError::StaleDecision { .. })),
        "a closed decision is refused: {reply:?}"
    );
    // The viewer is never sent the opponent's decisions: any other is not the open one.
    let other = DecisionId {
        seq: next.id.seq + 1,
        ..next.id
    };
    let (reply, _) = run(&mut session, SessionCommand::Delegate(other));
    assert!(
        matches!(refusal(&reply), Some(SessionError::StaleDecision { .. })),
        "a decision that is not the viewer's open one is refused: {reply:?}"
    );
    // The refusals left the open decision as it was.
    let (reply, _) = run(&mut session, SessionCommand::Delegate(next.id));
    assert_eq!(refusal(&reply), None);
    session.end();
}
