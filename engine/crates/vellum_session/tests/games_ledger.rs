use std::fs;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};
use vellum_session::bugs::{self, BugReport, Images, PageInfo};
use vellum_session::protocol::{OutcomeView, Side};
use vellum_session::replay::FORMAT_VERSION;
use vellum_session::{
    CandidateIndex, Game, GameUpdate, ReplayFile, Seat, SessionId, Sessions, StartGame, Status,
    StopsSetting, fault,
};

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
    let sessions = Sessions::new(&vellum_cards::CARDS, Some(replays), move |update| {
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
    let sessions = Sessions::new(&vellum_cards::CARDS, Some(replays.clone()), move |update| {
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
        let file = ReplayFile::load(path, &vellum_cards::CARDS).unwrap();
        Game::from_replay(&vellum_cards::CARDS, &file, session)
            .unwrap()
            .1
            .status
    };
    assert!(matches!(replayed(&old_path, old), Status::Over { .. }));
    assert!(matches!(replayed(&new_path, new), Status::Deciding { .. }));
    let before = std::fs::read_to_string(&ledger).unwrap();
    let entry: Value = serde_json::from_str(&before).unwrap();
    assert_eq!(entry["result"], "concession");
    assert_eq!(
        entry["replay"],
        old_path.file_name().unwrap().to_str().unwrap()
    );
    assert!(!old_path.with_extension("json.pending").exists());

    sessions.resume_replay(&old_path).unwrap();
    assert!(matches!(
        next_decision(&views).view.status,
        Status::Over { .. }
    ));
    sessions.close();
    assert_eq!(std::fs::read_to_string(ledger).unwrap(), before);
}

fn completion_replays() -> (ReplayFile, ReplayFile) {
    let start = super::sessions::start(11, StopsSetting::SMART);
    let mut game = Game::new(&vellum_cards::CARDS, &start, SessionId(1)).unwrap();
    assert!(
        std::iter::from_fn(|| game.next_view())
            .any(|view| matches!(view.status, Status::Deciding { .. }))
    );
    let unfinished = game.replay().clone();
    assert!(matches!(
        game.concede().unwrap().status,
        Status::Over { .. }
    ));
    (unfinished, game.replay().clone())
}

fn completion_record(replay: &str) -> String {
    json!({
        "date": "2026-12-01", "commit": "test", "agent": "random", "result": "concession",
        "turns": 0, "replay": replay,
    })
    .to_string()
}

fn ledger_sessions(replays: &Path, ledger: &Path) -> Sessions {
    Sessions::new(&vellum_cards::CARDS, Some(replays.to_owned()), |_| {})
        .with_ledger(ledger.to_owned())
        .on_calling_thread()
}

#[test]
fn a_pending_completion_before_replay_replacement_is_discarded_and_can_finish_again() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("games.jsonl");
    let replay = dir.path().join("1000-1.json");
    let pending = replay.with_extension("json.pending");
    let (unfinished, finished) = completion_replays();
    unfinished.save(&replay).unwrap();
    fs::write(
        replay.with_extension("partial"),
        finished.to_bytes().unwrap(),
    )
    .unwrap();
    fs::write(&pending, completion_record("1000-1.json")).unwrap();

    let sessions = ledger_sessions(dir.path(), &ledger);
    let resumed = sessions.resume_latest().session.unwrap();
    assert!(!ledger.exists());
    assert!(!pending.exists());
    sessions.concede(resumed).unwrap();
    let entry: Value = serde_json::from_slice(&fs::read(&ledger).unwrap()).unwrap();
    assert_eq!(entry["replay"], "1000-1.json");
    assert_eq!(entry["result"], "concession");
    assert!(!pending.exists());
}

#[test]
fn a_replaced_final_replay_counts_once_before_during_or_after_ledger_append() {
    let (_, finished) = completion_replays();
    let completion = completion_record("1000-1.json");
    let legacy =
        r#"{"date":"2025-01-01","commit":"old","agent":"random","result":"loss","turns":12}"#;
    for tail in ["", &completion[..completion.len() / 2], &completion] {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join("games.jsonl");
        let replay = dir.path().join("1000-1.json");
        let pending = replay.with_extension("json.pending");
        finished.save(&replay).unwrap();
        finished.save(&dir.path().join("2000-2.json")).unwrap();
        fs::write(&pending, &completion).unwrap();
        fs::write(&ledger, format!("{legacy}\n{tail}")).unwrap();

        for _ in 0..2 {
            let sessions = ledger_sessions(dir.path(), &ledger);
            assert_eq!(sessions.resume_latest().session, None);
            assert!(!pending.exists());
            let text = fs::read_to_string(&ledger).unwrap();
            assert_eq!(text.lines().next(), Some(legacy));
            let valid: Vec<_> = text
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .collect();
            assert_eq!(valid.len(), 2);
            assert_eq!(valid[1].to_string(), completion);
        }
    }
}

#[test]
fn future_and_unavailable_replays_keep_their_pending_completions_until_readable() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("games.jsonl");
    let future = dir.path().join("2000-2.json");
    let unavailable = dir.path().join("1000-1.json");
    let pending = [&future, &unavailable].map(|replay| {
        let path = replay.with_extension("json.pending");
        fs::write(
            &path,
            completion_record(replay.file_name().unwrap().to_str().unwrap()),
        )
        .unwrap();
        path
    });
    let (_, finished) = completion_replays();
    let newer = json!({ "formatVersion": FORMAT_VERSION + 1, "unknownFields": [] });
    fs::write(&future, newer.to_string()).unwrap();

    assert_eq!(
        ledger_sessions(dir.path(), &ledger).resume_latest().session,
        None
    );
    assert!(future.exists());
    assert!(pending.iter().all(|path| path.exists()));
    assert!(!ledger.exists());

    finished.save(&future).unwrap();
    finished.save(&unavailable).unwrap();
    assert_eq!(
        ledger_sessions(dir.path(), &ledger).resume_latest().session,
        None
    );
    assert!(pending.iter().all(|path| !path.exists()));
    assert_eq!(fs::read_to_string(&ledger).unwrap().lines().count(), 2);
}

#[test]
fn a_failed_ledger_append_leaves_the_saved_game_and_its_completion_for_startup() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("games.jsonl");
    let replays = dir.path().join("replays");
    fs::create_dir(&ledger).unwrap();
    let sessions = ledger_sessions(&replays, &ledger);
    let session = sessions
        .start_game(&super::sessions::start(11, StopsSetting::SMART), None)
        .unwrap();
    sessions.concede(session).unwrap();
    drop(sessions);

    let replay = fs::read_dir(&replays)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "json"))
        .unwrap();
    let pending = replay.with_extension("json.pending");
    let staged = fs::read_to_string(&pending).unwrap();
    let file = ReplayFile::load(&replay, &vellum_cards::CARDS).unwrap();
    let (_, view) = Game::replay_exactly(&vellum_cards::CARDS, &file, session).unwrap();
    assert!(matches!(view.status, Status::Over { .. }));

    fs::remove_dir(&ledger).unwrap();
    assert_eq!(
        ledger_sessions(&replays, &ledger).resume_latest().session,
        None
    );
    assert_eq!(fs::read_to_string(&ledger).unwrap().trim(), staged);
    assert!(!pending.exists());
}

#[test]
fn completed_games_are_appended_and_counted_in_reports() {
    let directory = tempfile::tempdir().unwrap();
    let ledger = directory.path().join("games.jsonl");
    let reports = directory.path().join("bugs");
    let (send, views) = channel();
    let sessions = Sessions::new(&vellum_cards::CARDS, None, move |update| {
        send.send(update).unwrap();
    })
    .with_ledger(ledger.clone());
    let mut start = StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed: 11,
        decks: [7, 8].map(|n| vec![(n, "Island".to_owned())]).into(),
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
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
                winner: Side::YOU, ..
            },
        } => "win",
        Status::Over {
            outcome:
                OutcomeView::Win {
                    winner: Side::OPPONENT,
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
    start.agents = StartGame::others(2, start.human, "greedy");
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
    let sessions = Sessions::new(&vellum_cards::CARDS, None, move |update| {
        send.send(update).unwrap();
    })
    .with_moves(move |session, m| send_move.send((session, m.clone())).unwrap());
    let start = StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed: 11,
        decks: [7, 8].map(|n| vec![(n, "Island".to_owned())]).into(),
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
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
