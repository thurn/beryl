use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use beryl_session::bugs::{self, BugReport, Images, PageInfo};
use beryl_session::protocol::{OutcomeView, Side};
use beryl_session::{
    CandidateIndex, Game, GameUpdate, ReplayFile, Seat, Sessions, StartGame, Status, StopsSetting,
    fault,
};
use serde_json::{Value, json};

fn next_decision(views: &Receiver<GameUpdate>) -> GameUpdate {
    loop {
        let update = views
            .recv_timeout(Duration::from_secs(120))
            .expect("the session appears hung: it emitted no view within 120 s");
        if matches!(
            update.view.status,
            Status::Deciding { .. } | Status::Over { .. }
        ) {
            return update;
        }
    }
}

fn report() -> BugReport {
    BugReport {
        description: "Test report".to_owned(),
        ai: false,
        snapshot: None,
        region: None,
        page: PageInfo {
            url: "/#/game".to_owned(),
            width: 1440.0,
            height: 900.0,
            scale: 1.0,
        },
        ui_log: json!([]),
        updates: Vec::new(),
        spec: None,
        spec_viewer: false,
        playground: None,
        manual: None,
    }
}

#[test]
fn a_failed_final_replay_is_not_counted_as_a_finished_game() {
    let directory = tempfile::tempdir().unwrap();
    let ledger = directory.path().join("games.jsonl");
    let replays = directory.path().join("replays");
    std::fs::write(&replays, "a file where the replay folder should be").unwrap();
    let (send, views) = channel();
    let sessions = Sessions::new(&beryl_cards::CARDS, Some(replays), move |update| {
        send.send(update).unwrap();
    })
    .with_ledger(ledger.clone());
    let session = sessions
        .start_game(&super::sessions::start(11, StopsSetting::SMART), None)
        .unwrap();
    assert!(matches!(
        next_decision(&views).view.status,
        Status::Deciding { .. }
    ));
    sessions.concede(session).unwrap();
    assert!(matches!(
        next_decision(&views).view.status,
        Status::Over { .. }
    ));
    sessions.close();
    assert!(!ledger.exists());
}

#[test]
fn a_detached_concession_has_its_own_final_replay_before_it_is_reported() {
    let directory = tempfile::tempdir().unwrap();
    let ledger = directory.path().join("games.jsonl");
    let replays = directory.path().join("replays");
    // Starting the first game must keep a replay path even if the directory cannot be made.
    std::fs::write(&replays, "a file where the replay folder should be").unwrap();
    let (release, released) = channel();
    fault::before_next_game_plays(move || released.recv_timeout(Duration::from_secs(120)).unwrap());
    let (send, views) = channel();
    let (started, paths) = channel();
    let (finished, results) = channel();
    let sessions = Sessions::new(&beryl_cards::CARDS, Some(replays.clone()), move |update| {
        send.send(update).unwrap();
    })
    .with_ledger(ledger.clone())
    .with_started(move |_, path, _| started.send(path.map(std::path::Path::to_owned)).unwrap())
    .with_finished(move |path| finished.send(path.to_owned()).unwrap());
    let start = super::sessions::start(11, StopsSetting::SMART);
    let old = sessions.start_game(&start, None).unwrap();
    sessions.concede(old).unwrap();
    std::fs::remove_file(&replays).unwrap();
    let new = sessions.start_game(&start, None).unwrap();
    assert_eq!(next_decision(&views).session, new);
    release.send(()).unwrap();
    sessions.close();

    let [old_path, new_path] = [(); 2].map(|()| paths.try_recv().unwrap().unwrap());
    assert_ne!(old_path, new_path);
    assert_eq!(results.try_recv().unwrap(), old_path);
    assert!(results.try_recv().is_err());
    let replayed = |path, session| {
        let file = ReplayFile::load(path, &beryl_cards::CARDS).unwrap();
        Game::from_replay(&beryl_cards::CARDS, &file, session)
            .unwrap()
            .1
            .status
    };
    assert!(matches!(replayed(&old_path, old), Status::Over { .. }));
    assert!(matches!(replayed(&new_path, new), Status::Deciding { .. }));
    let before = std::fs::read_to_string(&ledger).unwrap();
    let entry: Value = serde_json::from_str(&before).unwrap();
    assert_eq!(entry["result"], "concession");

    sessions.resume_replay(&old_path).unwrap();
    assert!(matches!(
        next_decision(&views).view.status,
        Status::Over { .. }
    ));
    sessions.close();
    assert_eq!(std::fs::read_to_string(ledger).unwrap(), before);
}

#[test]
fn completed_games_are_appended_and_counted_in_reports() {
    let directory = tempfile::tempdir().unwrap();
    let ledger = directory.path().join("games.jsonl");
    let reports = directory.path().join("bugs");
    let (send, views) = channel();
    let sessions = Sessions::new(&beryl_cards::CARDS, None, move |update| {
        send.send(update).unwrap();
    })
    .with_ledger(ledger.clone());
    let mut start = StartGame {
        format: beryl_session::Format::CONSTRUCTED,
        seed: 11,
        decks: [7, 8].map(|n| vec![(n, "Island".to_owned())]),
        human: Seat::P0,
        opponent: "random".to_owned(),
        stops: StopsSetting::SMART,
        sideboards: Default::default(),
    };
    sessions.start_game(&start, None).unwrap();
    let finished = loop {
        let update = next_decision(&views);
        match update.view.status {
            Status::Deciding { decision } => {
                sessions.choose(decision.id, CandidateIndex(0)).unwrap();
            }
            Status::Over { .. } => break update.view,
            _ => unreachable!(),
        }
    };
    let result = match finished.status {
        Status::Over {
            outcome: OutcomeView::Win {
                winner: Side::You, ..
            },
        } => "win",
        Status::Over {
            outcome:
                OutcomeView::Win {
                    winner: Side::Opponent,
                    ..
                },
        } => "loss",
        other => panic!("expected a game ending by drawing from an empty library: {other:?}"),
    };
    let entries = || {
        std::fs::read_to_string(&ledger)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>()
    };
    let first = entries();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["result"], result);
    assert_eq!(first[0]["agent"], "random");
    assert_eq!(first[0]["turns"], finished.turn.number);
    assert!(
        first[0]["commit"]
            .as_str()
            .is_some_and(|commit| !commit.is_empty())
    );
    assert_eq!(first[0]["date"].as_str().unwrap().len(), 10);

    let concede = |start: &StartGame| {
        let session = sessions.start_game(start, None).unwrap();
        assert!(matches!(
            next_decision(&views).view.status,
            Status::Deciding { .. }
        ));
        sessions.concede(session).unwrap();
        assert!(matches!(
            next_decision(&views).view.status,
            Status::Over { .. }
        ));
    };
    concede(&start);
    concede(&start);
    let played = entries();
    assert_eq!(played.len(), 3);
    assert_eq!(played[1]["result"], "concession");
    assert_eq!(played[2]["result"], "concession");

    let report = report();
    let write = || {
        let saved = bugs::write(
            &reports,
            &report,
            &Images::default(),
            &sessions,
            &bugs::Environment::current(),
        )
        .unwrap();
        std::fs::read_to_string(std::path::Path::new(&saved.path).join("report.md")).unwrap()
    };
    let first = write();
    assert!(first.contains("games_against_agent: 3\n"));
    assert!(first.contains("games_since_last_report: 3\n"));
    start.opponent = "greedy".to_owned();
    concede(&start);
    let second = write();
    assert!(second.contains("games_against_agent: 1\n"));
    assert!(second.contains("games_since_last_report: 1\n"));
}

/// `with_moves` hears every decision the agent makes in a whole game, with the game's session,
/// the same decisions the session keeps for a report.
#[test]
fn every_agent_decision_is_told_with_its_session() {
    let (send, views) = channel();
    let (send_move, moves) = channel();
    let sessions = Sessions::new(&beryl_cards::CARDS, None, move |update| {
        send.send(update).unwrap();
    })
    .with_moves(move |session, m| send_move.send((session, m.clone())).unwrap());
    let start = StartGame {
        format: beryl_session::Format::CONSTRUCTED,
        seed: 11,
        decks: [7, 8].map(|n| vec![(n, "Island".to_owned())]),
        human: Seat::P0,
        opponent: "random".to_owned(),
        stops: StopsSetting::SMART,
        sideboards: Default::default(),
    };
    let session = sessions.start_game(&start, None).unwrap();
    loop {
        let update = next_decision(&views);
        match update.view.status {
            Status::Deciding { decision } => {
                sessions.choose(decision.id, CandidateIndex(0)).unwrap();
            }
            Status::Over { .. } => break,
            _ => unreachable!(),
        }
    }
    let told: Vec<_> = moves.try_iter().collect();
    assert!(!told.is_empty(), "the agent decided in the game");
    assert!(told.iter().all(|(s, _)| *s == session));
    let told: Vec<_> = told.into_iter().map(|(_, m)| m).collect();
    assert_eq!(told, sessions.agent_moves());
}
