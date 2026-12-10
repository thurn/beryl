//! A game whose thread panics: the session journals the panic, forgets the game and tells its
//! caller, and the game resumes from its saved file. A game that ends any other way tells the
//! caller nothing.

use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use vellum_cards::CARDS;
use vellum_cards::decks::test_deck;
use vellum_session::journal::{self, Level};
use vellum_session::{
    CandidateIndex, DecisionId, GameUpdate, PlayerView, SessionError, SessionId, Sessions,
    StartGame, Status, StopsSetting, fault,
};

/// A limit that only a hung session reaches, far beyond any machine's time for these games.
const HANG: Duration = Duration::from_secs(120);

fn start(seed: u64) -> StartGame {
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
        agents: StartGame::others(2, Some(vellum_session::Seat::P0), "random"),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
    }
}

/// The next view of game `session` that asks the human something or ends the game.
fn to_decision(views: &Receiver<GameUpdate>, session: SessionId) -> PlayerView {
    loop {
        let update = views
            .recv_timeout(HANG)
            .expect("the session appears hung: it emitted no view within the hang limit");
        if update.session == session
            && matches!(
                update.view.status,
                Status::Deciding { .. } | Status::Over { .. }
            )
        {
            return update.view;
        }
    }
}

/// Waits until every game thread of dropped sessions has ended, and returns the sessions their
/// stop callback was called with. Each thread holds the callback, so its channel disconnects
/// only once the last thread is gone.
fn stops_after_drop(sessions: Sessions, stops: &Receiver<SessionId>) -> Vec<SessionId> {
    drop(sessions);
    let mut seen = Vec::new();
    loop {
        match stops.recv_timeout(HANG) {
            Ok(session) => seen.push(session),
            Err(RecvTimeoutError::Disconnected) => return seen,
            Err(RecvTimeoutError::Timeout) => panic!("a game thread did not end"),
        }
    }
}

#[test]
fn a_game_whose_thread_panics_is_forgotten_and_resumes_from_its_save() {
    let dir = std::env::temp_dir().join(format!("vellum-stopped-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (sent, views) = channel();
    let (stopped, stops) = channel();
    let sessions = Sessions::new(&CARDS, Some(dir.clone()), move |u| sent.send(u).unwrap())
        .with_stopped(move |session| stopped.send(session).unwrap());
    fault::panic_in_next_decision();
    let session = sessions
        .start_game(&start(0xFA_0001), Some("random"))
        .unwrap();
    assert_eq!(stops.recv_timeout(HANG), Ok(session), "the caller is told");

    assert!(
        journal::recent(journal::CAPACITY).iter().any(|r| {
            r.level == Level::Error
                && r.source == "session"
                && r.data["session"] == session.0
                && r.data["panic"]
                    .as_str()
                    .is_some_and(|p| p.contains("a test fault"))
        }),
        "the journal holds the panic"
    );
    let dead = DecisionId { session, seq: 1 };
    assert_eq!(
        sessions.choose(dead, CandidateIndex(0)),
        Err(SessionError::Ended)
    );
    assert_eq!(sessions.current(), None, "the dead game is forgotten");

    // The game saved before its stand-in's decision resumes from that save in a new session.
    let resumed = sessions
        .resume_latest()
        .session
        .expect("the saved game resumes");
    assert_ne!(resumed, session);
    assert!(matches!(
        to_decision(&views, resumed).status,
        Status::Deciding { .. }
    ));
    assert_eq!(
        stops_after_drop(sessions, &stops),
        Vec::new(),
        "called once"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_replaced_or_conceded_game_does_not_call_the_stop_callback() {
    let (sent, views) = channel();
    let (stopped, stops) = channel();
    let sessions = Sessions::new(&CARDS, None, move |u| sent.send(u).unwrap())
        .with_stopped(move |session| stopped.send(session).unwrap());
    let replaced = sessions.start_game(&start(0xFA_0002), None).unwrap();
    to_decision(&views, replaced);
    let conceded = sessions.start_game(&start(0xFA_0003), None).unwrap();
    to_decision(&views, conceded);
    sessions.concede(conceded).unwrap();
    assert!(matches!(
        to_decision(&views, conceded).status,
        Status::Over { .. }
    ));
    assert_eq!(stops_after_drop(sessions, &stops), Vec::new());
}
