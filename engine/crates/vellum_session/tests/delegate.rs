//! A decision the player handed to the AI ("Choose for me", `Sessions::delegate`) is recorded
//! as the player's own answer: a replay of the game resumes to the same position.

use std::sync::mpsc::channel;

use vellum_cards::CARDS;
use vellum_session::protocol::{Status, StopsSetting};
use vellum_session::{SessionError, Sessions};

use crate::sessions::{only_replay, start, to_decision};

#[test]
fn a_replay_with_delegated_answers_resumes_to_the_same_position() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("replays");
    let (sent, views) = channel();
    let sessions = Sessions::new(&CARDS, Some(dir.clone()), move |u| sent.send(u).unwrap())
        .on_calling_thread();
    sessions
        .start_game(&start(5, StopsSetting::SMART), None)
        .unwrap();
    let mut view = to_decision(&views);
    for _ in 0..8 {
        let Status::Deciding { decision } = &view.status else {
            break;
        };
        let id = decision.id;
        sessions.delegate(id).unwrap();
        assert!(
            matches!(
                sessions.delegate(id),
                Err(SessionError::NotDeciding | SessionError::StaleDecision { .. })
            ),
            "a decision already answered is refused"
        );
        view = to_decision(&views);
    }
    let played = sessions.progress().expect("the game is in progress");
    drop(sessions);
    let path = only_replay(&dir);

    let (sent, views) = channel();
    let resumed = Sessions::new(&CARDS, None, move |u| sent.send(u).unwrap()).on_calling_thread();
    resumed.resume_replay(&path).unwrap();
    let again = to_decision(&views);
    assert_eq!(resumed.progress(), Some(played));
    let (Status::Deciding { decision: before }, Status::Deciding { decision: after }) =
        (&view.status, &again.status)
    else {
        panic!("both games stand at a decision of the human's");
    };
    // The resumed game is another session, whose decisions are numbered afresh.
    let mut after = after.clone();
    after.id = before.id;
    assert_eq!(after, *before, "the resumed game asks the same decision");
}
