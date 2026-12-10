//! Closing sessions: `Sessions::close` stops every game and waits for its thread, so that a
//! client that closes leaves no thread of its library running, and the replay file a closed
//! game wrote is whole.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use vellum_cards::CARDS;
use vellum_cards::decks::test_deck;
use vellum_search::Budget;
use vellum_session::replay::ReplayFile;
use vellum_session::{GameUpdate, SessionId, Sessions, StartGame, Status, StopsSetting};
use vellum_threads::{registry, spawn_named};

/// A limit that only a hung session reaches, far beyond any machine's time for these games.
const HANG: Duration = Duration::from_secs(120);

/// The name the client gives its session thread, which owns the sessions.
const CLIENT_SESSION: &str = "session";

fn start(seed: u64, opponent: &str) -> StartGame {
    let deck: Vec<(u8, String)> = test_deck(seed)
        .list
        .iter()
        .map(|&(n, name)| (n, name.to_owned()))
        .collect();
    StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed,
        decks: vec![deck.clone(), deck],
        human: Some(vellum_session::Seat::P0),
        agents: StartGame::others(2, Some(vellum_session::Seat::P0), opponent),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
    }
}

/// Waits for the first view of game `session` that asks the human something.
fn to_decision(views: &Receiver<GameUpdate>, session: SessionId) {
    loop {
        let update = views
            .recv_timeout(HANG)
            .expect("the session appears hung: it emitted no view within the hang limit");
        if update.session == session && matches!(update.view.status, Status::Deciding { .. }) {
            return;
        }
    }
}

/// Neither the session thread nor any game thread is left in the registry.
fn assert_no_session_threads() {
    let left: Vec<String> = registry::running()
        .into_iter()
        .filter(|name| name == CLIENT_SESSION || name == vellum_session::SESSION_THREAD)
        .collect();
    assert!(left.is_empty(), "threads left after closing: {left:?}");
}

#[test]
fn closing_mid_game_leaves_no_thread_and_a_whole_replay() {
    let dir = tempfile::tempdir().unwrap();
    let replays = dir.path().to_owned();
    let session_thread = spawn_named(CLIENT_SESSION, move || {
        let (sent, views) = channel();
        let sessions = Sessions::new(&CARDS, Some(replays), move |u| {
            let _ = sent.send(u);
        });
        let session = sessions
            .start_game(&start(0xC105_0001, "random"), None)
            .unwrap();
        // The game waits on the human: it is in progress, with its thread blocked.
        to_decision(&views, session);
        sessions.close();
        assert!(
            sessions
                .concede(session)
                .is_err_and(|e| matches!(e, vellum_session::SessionError::Ended)),
            "a closed game takes no commands"
        );
    });
    session_thread.join().expect("the session thread");
    assert_no_session_threads();
    let files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    assert_eq!(files.len(), 1, "one replay file: {files:?}");
    // `load` parses the file and migrates it to the current format.
    ReplayFile::load(&files[0], &CARDS).expect("the closed game's replay loads");
}

/// A search that would not end by itself on its budget ends once the session closes: the join
/// in `close` returns. No time is asserted, only that it returns.
fn closing_stops_a_search(opponent: &str) {
    let opponent = opponent.to_owned();
    let session_thread = spawn_named(CLIENT_SESSION, move || {
        let budget = Budget {
            iterations: u32::MAX,
            trees: 2,
            parallel: true,
        };
        let sessions = Sessions::new(&CARDS, None, |_| {}).with_budget(budget);
        // The stand-in answers the human's decisions, so the game plays on to the agent's.
        sessions
            .start_game(&start(0xC105_0002, &opponent), Some("random"))
            .unwrap();
        // Wait until the agent is searching: its rollouts count up.
        let before = vellum_search::rollouts_run();
        let waited = std::time::Instant::now();
        while vellum_search::rollouts_run() == before {
            assert!(waited.elapsed() < HANG, "the agent never searched");
            std::thread::sleep(Duration::from_millis(1));
        }
        sessions.close();
    });
    session_thread.join().expect("the session thread");
    assert_no_session_threads();
}

#[test]
fn closing_stops_a_tree_search_in_progress() {
    closing_stops_a_search("mcts-hidden");
}

#[test]
fn closing_stops_the_apps_opponent_in_progress() {
    closing_stops_a_search(vellum_search::CHAMPION);
}
