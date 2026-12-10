//! A game started from the start screen at an effort level below the champion's usual work:
//! its replay names the opponent with that work, and resuming the replay builds the opponent
//! from the name alone. The client's calibrated effort (`Settings::calibrated_effort`) is a
//! client setting the session never reads, so it cannot change the work a resumed game
//! searches with.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use vellum_session::{GameUpdate, ReplayFile, Sessions, StartRequest, Status};

/// The work the start screen sends at effort level 15: 15 x 400k engine steps a decision.
const LEVEL_15: u64 = 6_000_000;

fn next_view(views: &Receiver<GameUpdate>, done: impl Fn(&Status) -> bool) -> GameUpdate {
    loop {
        let update = views
            .recv_timeout(Duration::from_secs(120))
            .expect("the session appears hung: it emitted no view within 120 s");
        if done(&update.view.status) {
            return update;
        }
    }
}

#[test]
fn a_game_at_effort_15_names_its_opponent_with_6m_and_resumes_at_6m() {
    let directory = tempfile::tempdir().unwrap();
    let (send, views) = channel();
    let (started, paths) = channel();
    let sessions = Sessions::new(
        &vellum_cards::CARDS,
        Some(directory.path().to_owned()),
        move |update| {
            let _ = send.send(update);
        },
    )
    .with_started(move |_, path, _| {
        let _ = started.send(path.map(std::path::Path::to_owned));
    });
    let session = sessions
        .start(&StartRequest {
            format: None,
            opponents: None,
            agent: vellum_search::CHAMPION.to_owned(),
            seed: Some(11),
            fair: false,
            deck: vellum_protocol::RANDOM_DECK.to_owned(),
            opponent_deck: None,
            work: Some(LEVEL_15),
        })
        .unwrap();
    next_view(&views, |status| matches!(status, Status::Deciding { .. }));
    sessions.concede(session).unwrap();
    next_view(&views, |status| matches!(status, Status::Over { .. }));
    sessions.close();
    let path = paths.try_recv().unwrap().expect("the game has a replay");

    let file = ReplayFile::load(&path, &vellum_cards::CARDS).unwrap();
    assert_eq!(file.agent(), vellum_search::champion_at(LEVEL_15));
    let work = file.agent().rsplit_once('@').map(|(_, work)| work);
    assert_eq!(work.and_then(vellum_search::parse_work), Some(LEVEL_15));

    sessions.resume_replay(&path).unwrap();
    next_view(&views, |status| matches!(status, Status::Over { .. }));
    sessions.close();
}
