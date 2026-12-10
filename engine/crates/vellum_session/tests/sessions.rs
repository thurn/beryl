//! Sessions end to end: a scripted human against an agent through the session API, the replay
//! file it leaves, and what its views may show.

use std::sync::mpsc::channel;

use vellum_cards::CARDS;
use vellum_cards::decks::{fuzz_deck, test_deck, test_pairing};
use vellum_engine::event::Event;
use vellum_engine::rng::SplitMix64;
use vellum_engine::state::Pending;
use vellum_engine::{
    Decision, GameTable, Large, Layout, Observation, Relayout, Replay, Scratch, Seat, SlotId,
    Small, State, Step, next,
};
use vellum_search::Budget;
use vellum_session::preview::add_previews;
use vellum_session::prompt::add_opening_state;
use vellum_session::protocol::{
    DecisionView, GameEvent, LossReason, Moment, OutcomeView, Side, StackItem,
    hold_back_activation_being_paid, player_view,
};
use vellum_session::{
    CandidateIndex, DecisionId, Game, PlayerView, ReplayFile, Resumed, SessionError, SessionId,
    Sessions, StartGame, Status, StopsSetting,
};

fn owned(deck: &[(u8, &str)]) -> Vec<(u8, String)> {
    deck.iter().map(|&(n, name)| (n, name.to_owned())).collect()
}

#[test]
fn deadguy_ale_can_start_from_the_client_deck_picker() {
    use vellum_cards::decks::{DEADGUY_ALE, DEADGUY_ALE_SIDEBOARD};

    let choice = vellum_protocol::DECKS
        .iter()
        .find(|choice| choice.title == "Deadguy Ale")
        .unwrap();
    assert!(!choice.shared);
    let game = vellum_session::start_game(choice.key, "greedy", 11).unwrap();
    assert_eq!(game.format, vellum_session::Format::CONSTRUCTED);
    assert_eq!(game.decks, [(); 2].map(|()| owned(DEADGUY_ALE)));
    assert_eq!(
        game.sideboards,
        [(); 2].map(|()| owned(DEADGUY_ALE_SIDEBOARD))
    );
}

#[test]
fn jeskai_control_can_start_from_the_client_deck_picker() {
    use vellum_cards::decks::{LEGACY_JESKAI_CONTROL, LEGACY_JESKAI_CONTROL_SIDEBOARD};

    let choice = vellum_protocol::DECKS
        .iter()
        .find(|choice| choice.title == "Jeskai Control")
        .unwrap();
    assert!(!choice.shared);
    let game = vellum_session::start_game(choice.key, "greedy", 11).unwrap();
    assert_eq!(game.format, vellum_session::Format::CONSTRUCTED);
    assert_eq!(game.decks, [(); 2].map(|()| owned(LEGACY_JESKAI_CONTROL)));
    assert_eq!(
        game.sideboards,
        [(); 2].map(|()| owned(LEGACY_JESKAI_CONTROL_SIDEBOARD))
    );
}

#[test]
fn every_deck_on_the_start_screen_deals_and_reaches_a_view() {
    // The Lands main deck has 61 cards, and the session once refused to deal it: the start
    // screen offered a deck that could not be played. Every deck it offers fits the Small
    // layout, which search and rollouts run on.
    for choice in vellum_protocol::DECKS.iter().filter(|c| c.format.is_none()) {
        let start = vellum_session::start_game(choice.key, "random", 11).unwrap();
        let mut game = Game::new(&CARDS, &start, SessionId(1))
            .unwrap_or_else(|e| panic!("{} does not deal: {e:?}", choice.title));
        assert!(
            game.large().is_none(),
            "{} is not dealt in Small",
            choice.title
        );
        assert!(game.next_view().is_some(), "{} sends no view", choice.title);
    }
    // A deck one card larger than Small's deck slots is dealt in Large.
    let mut lands = vellum_session::start_game("legacy-lands", "random", 11).unwrap();
    for deck in &mut lands.decks {
        deck.push((40, "Forest".to_owned()));
        let cards: usize = deck.iter().map(|&(n, _)| usize::from(n)).sum();
        assert_eq!(cards, <Small as Layout>::Slot::DECK_SLOTS + 1);
    }
    let mut game = Game::new(&CARDS, &lands, SessionId(1)).unwrap();
    assert!(game.large().is_some(), "a 101-card deck is dealt in Large");
    assert!(game.next_view().is_some(), "a 101-card deck sends no view");
}

/// A game against the random agent between the two fixed test decks, shuffled by `seed`.
/// Tests that need a game to go a certain way (long enough, reaching a decision of the agent's)
/// play these decks, which do not change as cards are written.
pub(crate) fn start(seed: u64, stops: StopsSetting) -> StartGame {
    StartGame {
        decks: test_pairing(seed).iter().map(|d| owned(d.list)).collect(),
        ..fuzz_start(seed, stops)
    }
}

/// A game against the random agent between two fuzz decks drawn from `seed`, for rules that
/// hold whatever the cards.
fn fuzz_start(seed: u64, stops: StopsSetting) -> StartGame {
    StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed,
        decks: vec![owned(&fuzz_deck(seed)), owned(&fuzz_deck(seed ^ 1 << 40))],
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops,
        sideboards: Vec::new(),
    }
}

const SESSION: SessionId = SessionId(1);

fn decision(view: &PlayerView) -> &DecisionView {
    match &view.status {
        Status::Deciding { decision } => decision,
        status => panic!("no decision is open: {status:?}"),
    }
}

/// The scripted human: a fixed pattern over the candidates, never the agent's stream.
fn script(view: &PlayerView) -> (DecisionId, CandidateIndex) {
    let d = decision(view);
    let n = d.candidates.len() as u32;
    (d.id, CandidateIndex(((d.id.seq * 7 + 3) % n) as u16))
}

/// Plays on to the human's next decision or the end, and returns the view there.
fn to_human(game: &mut Game) -> PlayerView {
    let mut last = None;
    while let Some(view) = game.next_view() {
        last = Some(view);
    }
    last.expect("the game plays on from where it is")
}

/// Plays the scripted human's answer to `view`, and on to their next decision or the end.
fn play(game: &mut Game, view: &PlayerView) -> PlayerView {
    let (id, index) = script(view);
    game.choose(game.answer(id, index).unwrap());
    to_human(game)
}

#[test]
fn a_resumed_game_keeps_its_callers_search_budget() {
    let mut start = start(11, StopsSetting::SMART);
    start.agents = StartGame::others(2, start.human, "mcts-hidden");
    let budget = Budget {
        iterations: 4,
        trees: 2,
        parallel: false,
    };
    let mut game = Game::with_budget(&CARDS, &start, SESSION, budget).unwrap();
    let mut view = to_human(&mut game);
    for _ in 0..30 {
        if vellum_session::ai::latest(&game.agent_moves())
            .iter()
            .any(|m| m.search.is_some())
        {
            break;
        }
        view = play(&mut game, &view);
    }
    let first = vellum_session::ai::latest(&game.agent_moves());
    assert!(first.iter().any(|m| m.search.is_some()));
    assert!(
        first
            .iter()
            .all(|m| m.search.as_ref().is_none_or(|s| s.rollouts <= 4))
    );

    let (mut resumed, mut view) =
        Game::from_replay_with_budget(&CARDS, game.replay(), SESSION, budget).unwrap();
    for _ in 0..30 {
        if vellum_session::ai::latest(&resumed.agent_moves())
            .iter()
            .any(|m| m.search.is_some())
        {
            break;
        }
        view = play(&mut resumed, &view);
    }
    let next = vellum_session::ai::latest(&resumed.agent_moves());
    assert!(next.iter().any(|m| m.search.is_some()));
    assert!(
        next.iter()
            .all(|m| m.search.as_ref().is_none_or(|s| s.rollouts <= 4))
    );
}

#[test]
fn a_scripted_human_plays_a_whole_game_and_its_replay_reproduces_it() {
    let dir = tempfile::tempdir().unwrap();
    let (sent, views) = channel();
    let (finished, reported) = finished_files();
    let sessions = Sessions::new(&CARDS, Some(dir.path().to_owned()), move |u| {
        sent.send(u).unwrap();
    })
    .with_finished(finished);
    let session = sessions
        .start_game(
            &StartGame {
                decks: vec![owned(test_deck(11).list), owned(test_deck(11).list)],
                ..start(11, StopsSetting::SMART)
            },
            None,
        )
        .unwrap();
    let mut decisions = 0;
    let last = loop {
        let update = views.recv().unwrap();
        assert_eq!(update.session, session);
        let view = update.view;
        match view.status {
            Status::Over { .. } => break view,
            Status::Deciding { .. } => {}
            _ => continue,
        }
        decisions += 1;
        // Halfway through, the human asks for every priority, which the replay must record.
        if decisions == 20 {
            sessions.set_stops(session, StopsSetting::EXACT).unwrap();
            let again = views.recv().unwrap().view;
            assert_eq!(decision(&again).id, decision(&view).id);
            assert_eq!(again.stops, StopsSetting::EXACT);
        }
        let (id, index) = script(&view);
        let candidates = decision(&view).candidates.len();
        let stale = DecisionId {
            seq: id.seq + 1,
            ..id
        };
        assert_eq!(
            sessions.choose(stale, index),
            Err(SessionError::StaleDecision {
                decision: stale,
                open: id
            })
        );
        let past = CandidateIndex(candidates as u16);
        assert_eq!(
            sessions.choose(id, past),
            Err(SessionError::NoSuchCandidate {
                index: past,
                candidates
            })
        );
        let other = SessionId(session.0 + 1);
        assert_eq!(
            sessions.choose(
                DecisionId {
                    session: other,
                    ..id
                },
                index
            ),
            Err(SessionError::StaleSession { session: other })
        );
        sessions.choose(id, index).unwrap();
        // A second click on the same candidate finds the decision answered: none open yet, or
        // already the next one, if the game got there first.
        let again = sessions.choose(id, index);
        let answered = match again {
            Err(SessionError::NotDeciding) => true,
            Err(SessionError::StaleDecision { decision, open }) => {
                decision == id && open.seq > id.seq
            }
            _ => false,
        };
        assert!(answered, "{again:?}");
    };
    assert!(decisions > 40, "a short game: {decisions} decisions");
    let past = DecisionId {
        session,
        seq: decisions,
    };
    assert_eq!(
        sessions.choose(past, CandidateIndex(0)),
        Err(SessionError::NotDeciding)
    );

    sessions.close();
    let path = the_only_replay_reproduces(dir.path(), session, &last, decisions);
    assert_eq!(*reported.lock().unwrap(), [path], "reported once");
    // The end says why the loser lost.
    if let Status::Over {
        outcome: OutcomeView::Win { winner, reason, .. },
    } = last.status
    {
        let loser = match winner {
            Side::OPPONENT => last.players.you(),
            _ => last.players.at(Side::OPPONENT),
        };
        let by_life = loser.life <= 0;
        assert_eq!(reason == LossReason::Life, by_life, "{reason:?}");
        assert!(by_life || reason == LossReason::Library || reason == LossReason::Effect);
    }
}

/// The views a session emits until the next that asks the human something or ends the game.
/// A session that stops emitting fails the test rather than hanging it (the limit is far
/// beyond any machine's time for these games against the random agent).
pub(crate) fn to_decision(
    views: &std::sync::mpsc::Receiver<vellum_session::GameUpdate>,
) -> PlayerView {
    loop {
        let view = views
            .recv_timeout(std::time::Duration::from_secs(120))
            .expect("the session appears hung: it emitted no view within the hang limit")
            .view;
        if matches!(view.status, Status::Deciding { .. } | Status::Over { .. }) {
            return view;
        }
    }
}

#[test]
fn the_latest_view_of_the_game_in_progress_is_kept_for_a_reloaded_ui() {
    let (sent, views) = channel();
    let sessions = Sessions::new(&CARDS, None, move |u| sent.send(u).unwrap());
    assert_eq!(sessions.current(), None, "no game");
    let first = sessions
        .start_game(&start(2, StopsSetting::SMART), None)
        .unwrap();
    let view = to_decision(&views);
    // The session waits on the human, so nothing follows the decision.
    let current = sessions.current().unwrap();
    assert_eq!((current.session, &current.view), (first, &view));
    let (id, index) = script(&view);
    sessions.choose(id, index).unwrap();
    let view = to_decision(&views);
    assert_eq!(sessions.current().unwrap().view, view);

    // A new game's views replace the old game's.
    let second = sessions
        .start_game(&start(3, StopsSetting::SMART), None)
        .unwrap();
    assert!(sessions.current().is_none_or(|u| u.session == second));
    let view = loop {
        let update = views
            .recv_timeout(std::time::Duration::from_secs(120))
            .expect("the session appears hung: it emitted no view within the hang limit");
        if update.session == second && matches!(update.view.status, Status::Deciding { .. }) {
            break update.view;
        }
    };
    assert_eq!(sessions.current().unwrap().view, view);
}

#[test]
fn a_concession_ends_the_game_in_defeat_and_its_replay_reproduces_it() {
    let dir = tempfile::tempdir().unwrap();
    let (sent, views) = channel();
    let (finished, reported) = finished_files();
    let sessions = Sessions::new(&CARDS, Some(dir.path().to_owned()), move |u| {
        sent.send(u).unwrap();
    })
    .with_finished(finished);
    let session = sessions
        .start_game(&start(4, StopsSetting::SMART), None)
        .unwrap();
    let mut view = to_decision(&views);
    for _ in 0..10 {
        let (id, index) = script(&view);
        sessions.choose(id, index).unwrap();
        view = to_decision(&views);
    }
    assert!(matches!(view.status, Status::Deciding { .. }));
    sessions.concede(session).unwrap();
    let over = to_decision(&views);
    assert_eq!(
        over.status,
        Status::Over {
            outcome: OutcomeView::Win {
                winner: Side::OPPONENT,
                reason: LossReason::Concede,
                by: None,
            }
        }
    );
    assert!(
        over.events
            .iter()
            .any(|e| matches!(e, GameEvent::Lose { player: Side::YOU })),
        "the log hears of the loss"
    );
    assert_eq!(sessions.current().unwrap().view, over);
    // The decision open when they conceded is closed.
    let (id, index) = script(&view);
    assert_eq!(sessions.choose(id, index), Err(SessionError::NotDeciding));

    sessions.close();
    let path = only_replay(dir.path());
    let file = ReplayFile::load(&path, &CARDS).unwrap();
    let (_, replayed) = Game::from_replay(&CARDS, &file, session).unwrap();
    assert_eq!(replayed.status, over.status);
    // The game's end was reported once, with the file that holds it.
    assert_eq!(*reported.lock().unwrap(), [path]);
}

/// The path of the one replay file in `dir`, after checking that it holds more than
/// `decisions` choices and replays game `session` to `last`.
fn the_only_replay_reproduces(
    dir: &std::path::Path,
    session: SessionId,
    last: &PlayerView,
    decisions: u32,
) -> std::path::PathBuf {
    let replays: Vec<_> = std::fs::read_dir(dir).unwrap().collect();
    assert_eq!(replays.len(), 1, "one replay file per game");
    let path = replays[0].as_ref().unwrap().path();
    let file = ReplayFile::load(&path, &CARDS).unwrap();
    assert!(file.log.len() > decisions as usize);
    let (_, replayed) = Game::from_replay(&CARDS, &file, session).unwrap();
    assert_eq!(&replayed, last);
    path
}

/// A callback for `Sessions::with_finished` and the paths it was called with.
#[allow(clippy::type_complexity)]
fn finished_files() -> (
    impl Fn(&std::path::Path) + Send + Sync + 'static,
    std::sync::Arc<std::sync::Mutex<Vec<std::path::PathBuf>>>,
) {
    let reported = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let into = std::sync::Arc::clone(&reported);
    (
        move |path: &std::path::Path| into.lock().unwrap().push(path.to_owned()),
        reported,
    )
}

#[test]
fn a_concession_is_taken_where_the_game_waits_on_a_decision() {
    let mut game = Game::new(&CARDS, &start(6, StopsSetting::EXACT), SESSION).unwrap();
    let mut seen = (false, false);
    loop {
        let view = game
            .next_view()
            .expect("the agent decides before the game ends");
        match view.status {
            // A step began and the game plays on: there is no decision to concede at.
            Status::Playing => {
                assert_eq!(game.concede(), None);
                seen.0 = true;
            }
            // The agent decides next; it never does.
            Status::Thinking if seen.0 => {
                let before = game.replay().log.len();
                let over = game.concede().unwrap();
                assert!(matches!(
                    over.status,
                    Status::Over {
                        outcome: OutcomeView::Win {
                            winner: Side::OPPONENT,
                            reason: LossReason::Concede,
                            by: None,
                        }
                    }
                ));
                assert_eq!(
                    game.replay().log.len(),
                    before + 1,
                    "the agent never decided"
                );
                assert_eq!(game.next_view(), None, "the game is over");
                assert_eq!(game.concede(), None, "a game ends once");
                seen.1 = true;
                break;
            }
            Status::Deciding { .. } => {
                let (id, index) = script(&view);
                game.choose(game.answer(id, index).unwrap());
            }
            _ => {}
        }
    }
    assert!(seen.1);
    let (_, replayed) = Game::from_replay(&CARDS, game.replay(), SESSION).unwrap();
    assert!(matches!(replayed.status, Status::Over { .. }));
}

#[test]
fn a_replay_cut_at_a_decision_resumes_there() {
    let mut game = Game::new(&CARDS, &start(3, StopsSetting::EXACT), SESSION).unwrap();
    let mut view = to_human(&mut game);
    for _ in 0..30 {
        view = play(&mut game, &view);
    }
    let (_, resumed) = Game::from_replay(&CARDS, game.replay(), SESSION).unwrap();
    assert_eq!(resumed, view);
}

/// The one replay file in `dir`.
pub(crate) fn only_replay(dir: &std::path::Path) -> std::path::PathBuf {
    let files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// Answers `n` of the human's decisions through `sessions` by the script, from `view`, and
/// returns each view they were asked at after it.
pub(crate) fn answer(
    sessions: &Sessions,
    views: &std::sync::mpsc::Receiver<vellum_session::GameUpdate>,
    mut view: PlayerView,
    n: usize,
) -> Vec<PlayerView> {
    let mut seen = Vec::new();
    for _ in 0..n {
        let (id, index) = script(&view);
        sessions.choose(id, index).unwrap();
        view = to_decision(views);
        seen.push(view.clone());
    }
    seen
}

#[test]
fn a_game_resumed_from_its_save_plays_on_as_if_it_never_stopped() {
    // The same game played through without stopping.
    let mut game = Game::new(&CARDS, &start(3, StopsSetting::EXACT), SESSION).unwrap();
    let mut expected = vec![to_human(&mut game)];
    for _ in 0..30 {
        let next = play(&mut game, expected.last().unwrap());
        expected.push(next);
    }

    let dir = tempfile::tempdir().unwrap();
    let (sent, views) = channel();
    let first = Sessions::new(&CARDS, Some(dir.path().to_owned()), move |u| {
        sent.send(u).unwrap();
    });
    first
        .start_game(&start(3, StopsSetting::EXACT), None)
        .unwrap();
    let mut played = vec![to_decision(&views)];
    played.extend(answer(&first, &views, played[0].clone(), 15));
    // The app quits at the human's decision.
    drop(first);
    let path = only_replay(dir.path());
    let mut saved = ReplayFile::load(&path, &CARDS).unwrap();
    assert!(saved.commit.is_some(), "the save names its build");
    // A file from before saves named their build still resumes.
    saved.commit = None;
    saved.save(&path).unwrap();

    let (sent, views) = channel();
    let second = Sessions::new(&CARDS, Some(dir.path().to_owned()), move |u| {
        sent.send(u).unwrap();
    });
    let session = (second.resume_latest().session).expect("the unfinished game resumes");
    assert_eq!(
        second.resume_latest().session,
        Some(session),
        "a game is in progress"
    );
    let resumed = to_decision(&views);
    assert_eq!(
        &resumed,
        played.last().unwrap(),
        "it resumes where it stopped"
    );
    played.extend(answer(&second, &views, resumed, 15));
    assert_eq!(played, expected);

    // The resumed game keeps saving to its file, which is written as of the newest decision
    // once the sessions drop.
    drop(second);
    assert_eq!(only_replay(dir.path()), path);
    let saved = ReplayFile::load(&path, &CARDS).unwrap();
    assert_eq!(saved.log, game.replay().log);
    assert!(saved.commit.is_some());
}

/// The human's decisions a resume is tried at, and the views after it compared.
const RESUME_AT: usize = 24;
const RESUME_VIEWS: usize = 20;

/// For each of the human's first [`RESUME_AT`] decisions, a game resumed from its save there
/// shows the same next [`RESUME_VIEWS`] views as the game that never stopped, against
/// `opponent` in the games of `seeds`. A replay answers the agent's recorded decisions without
/// asking it, so this holds only because an agent's randomness for each decision comes from
/// its seed and the decision's index among its own, which the game counts over the decisions
/// the replay answers too.
fn resumes_play_on_as_if_never_stopped(opponent: &str, seeds: std::ops::Range<u64>) {
    for seed in seeds {
        let start = StartGame {
            agents: StartGame::others(2, Some(Seat::P0), opponent),
            ..start(seed, StopsSetting::EXACT)
        };
        let mut game = Game::new(&CARDS, &start, SESSION).unwrap();
        let mut views = vec![to_human(&mut game)];
        let mut saves = Vec::new();
        while views.len() <= RESUME_AT + RESUME_VIEWS
            && matches!(views.last().unwrap().status, Status::Deciding { .. })
        {
            saves.push(game.replay().clone());
            let next = play(&mut game, views.last().unwrap());
            views.push(next);
        }
        for (k, save) in saves.iter().enumerate().take(RESUME_AT) {
            let (mut resumed, view) = Game::from_replay(&CARDS, save, SESSION).unwrap();
            assert_eq!(
                view, views[k],
                "{opponent}, seed {seed}: resumed at decision {k}"
            );
            let mut view = view;
            for (n, expected) in views.iter().enumerate().skip(k + 1).take(RESUME_VIEWS) {
                view = play(&mut resumed, &view);
                assert_eq!(
                    &view, expected,
                    "{opponent}, seed {seed}: resumed at decision {k}, decision {n}"
                );
            }
        }
    }
}

#[test]
fn a_game_against_the_random_agent_resumes_at_any_decision() {
    resumes_play_on_as_if_never_stopped("random", 0..6);
}

/// The expert deals the cards it cannot see from its seed when it simulates combat.
#[test]
fn a_game_against_the_expert_resumes_at_any_decision() {
    resumes_play_on_as_if_never_stopped("expert", 0..3);
}

#[test]
fn only_an_unfinished_game_that_still_replays_is_resumed() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("replays");
    let (sent, views) = channel();
    // Exercise resume selection on this thread. The replay writer still saves on its own thread.
    let sessions = Sessions::new(&CARDS, Some(dir.clone()), move |u| sent.send(u).unwrap())
        .on_calling_thread();
    assert_eq!(
        sessions.resume_latest().session,
        None,
        "no replay directory"
    );
    assert_eq!(
        Sessions::new(&CARDS, None, |_| {}).resume_latest().session,
        None,
        "no replays at all"
    );

    // A game that ended is not resumed.
    let session = sessions
        .start_game(&start(4, StopsSetting::SMART), None)
        .unwrap();
    let view = to_decision(&views);
    answer(&sessions, &views, view, 3);
    sessions.concede(session).unwrap();
    assert!(matches!(to_decision(&views).status, Status::Over { .. }));
    drop(sessions);
    let over = only_replay(&dir);
    let (sent, views) = channel();
    let (finished, reported) = finished_files();
    let sessions = Sessions::new(&CARDS, Some(dir.clone()), move |u| sent.send(u).unwrap())
        .with_finished(finished)
        .on_calling_thread();
    assert_eq!(
        sessions.resume_latest(),
        Resumed::default(),
        "the newest game is over"
    );
    assert_eq!(sessions.current(), None);
    assert!(
        reported.lock().unwrap().is_empty(),
        "an ended game is not reported again"
    );

    // Nor is a newer file that no longer replays, which is moved aside: the player starts a
    // new game.
    let mut unknown = ReplayFile::load(&over, &CARDS).unwrap();
    unknown.log.truncate(unknown.log.len() / 2);
    unknown.decks[1][0].1 = "No Such Card".to_owned();
    let newer = dir.join("9999999998-1.json");
    unknown.save(&newer).unwrap();
    let moved = Resumed {
        session: None,
        moved_aside: 1,
    };
    assert_eq!(sessions.resume_latest(), moved, "an unknown card");
    std::fs::write(dir.join("9999999999-1.json"), "{ not a replay").unwrap();
    assert_eq!(sessions.resume_latest(), moved, "a corrupt file");
    assert!(dir.join("unreadable/9999999998-1.json").is_file());
    assert!(dir.join("unreadable/9999999999-1.json").is_file());
    assert!(views.try_recv().is_err(), "nothing was shown");
    let session = sessions
        .start_game(&start(5, StopsSetting::SMART), None)
        .unwrap();
    assert!(matches!(
        to_decision(&views).status,
        Status::Deciding { .. }
    ));
    assert_eq!(
        sessions.resume_latest().session,
        Some(session),
        "a game is in progress"
    );
}

#[test]
fn a_stopped_game_lets_the_agent_decide_no_more() {
    let mut game = Game::new(&CARDS, &start(7, StopsSetting::EXACT), SESSION).unwrap();
    let mut view = to_human(&mut game);
    // Play to a decision whose answer hands the agent the next one, found on a replayed copy.
    let agent_decides_next = |game: &Game, view: &PlayerView| {
        let (mut probe, _) = Game::from_replay(&CARDS, game.replay(), SESSION).unwrap();
        play(&mut probe, view);
        probe.replay().log.len() > game.replay().log.len() + 1
    };
    while !agent_decides_next(&game, &view) {
        view = play(&mut game, &view);
        assert!(
            matches!(view.status, Status::Deciding { .. }),
            "the agent never decided"
        );
    }
    let before = game.replay().log.len();
    game.stop_flag()
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let stopped = play(&mut game, &view);
    assert_eq!(game.replay().log.len(), before + 1, "the agent decided");
    assert_eq!(stopped.status, Status::Stopped);
    assert_eq!(
        game.answer(decision(&view).id, CandidateIndex(0)),
        Err(SessionError::NotDeciding)
    );
}

#[test]
fn no_view_shows_an_identity_its_viewer_does_not_know() {
    let mut rng = SplitMix64::new(5);
    let mut events = 0;
    for seed in 0..6 {
        let stops = if seed % 2 == 0 {
            StopsSetting::SMART
        } else {
            StopsSetting::EXACT
        };
        // Fuzz decks reach the most cards; the fixed decks' games count the events compared.
        let fixed = seed >= 3;
        let start = if fixed { start } else { fuzz_start };
        let mut game = Game::new(&CARDS, &start(seed, stops), SESSION).unwrap();
        while let Some(view) = game.next_view() {
            let history = game.events();
            let t = game.table();
            // A game widens into Large once it outgrows Small, as one with Illusionary Mask does.
            let compared = match game.large() {
                Some(s) => views_agree(s, t, &view, &history, &mut rng, seed),
                None => views_agree(game.state(), t, &view, &history, &mut rng, seed),
            };
            let Some(compared) = compared else { break };
            if fixed {
                events += compared;
            }
            if matches!(view.status, Status::Deciding { .. }) {
                let (id, index) = script(&view);
                game.choose(game.answer(id, index).unwrap());
            }
        }
    }
    assert!(events > 1000, "only {events} events compared");
}

/// Checks `view`, the human's view of the game `s` of the cards of `t` after the events
/// `history`, against what the human knows: [`no_view_shows_an_identity_its_viewer_does_not_know`].
/// Returns how many events it compared, or none once the game is over.
fn views_agree<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    view: &PlayerView,
    history: &[Event<Large>],
    rng: &mut SplitMix64,
    seed: u64,
) -> Option<usize> {
    // The position the human decides in: a paused resolution's, replayed.
    let mut x = Scratch::new();
    let known = vellum_engine::view(s, t, &mut x);
    for o in &view.objects {
        if o.name.is_some() {
            assert!(
                known.knows(Seat::P0, L::Slot::from_num(o.slot.0).unwrap()),
                "seed {seed}: slot {} is named but unknown",
                o.slot
            );
        }
    }
    // A state with every unknown card dealt anew, consistent with what the human
    // knows, gives the same view, events included: nothing in it depends on a hidden
    // identity. The redealt view converts the same engine events, so this covers what
    // a conversion reads through the observation; engine events name objects by slot
    // only, so that is all an identity could come from. A paused resolution replays
    // its body under the redealt state's own random streams, so those positions are
    // left to the check above.
    let resolving = matches!(s.pending(), Pending::Resolving(_));
    if resolving && let Status::Deciding { decision } = &view.status {
        // The paused resolution's entry, the top of the committed stack, is named.
        assert!(
            decision.resolving.is_some(),
            "seed {seed}: a paused resolution without its entry"
        );
    }
    if resolving && matches!(view.status, Status::Thinking) {
        // The agent answering it, the entry stays on the human's stack, its card too.
        let top = view.stack.last().expect("a paused resolution's entry");
        if let StackItem::Spell { slot, .. } = top {
            assert!(
                view.objects.iter().any(|o| o.slot == *slot),
                "seed {seed}: a resolving spell without its card"
            );
        }
    }
    if !resolving {
        let mut d = None;
        let moment = match &view.status {
            Status::Deciding { decision } if decision.halt => Moment::Halted(decision.id),
            Status::Deciding { decision } => {
                Moment::Deciding(decision.id, d.insert(open_decision(s, t)), None)
            }
            Status::Thinking => Moment::Thinking {
                resolving: None,
                decision: Some(d.insert(open_decision(s, t))),
            },
            Status::Playing => Moment::Playing,
            Status::Free => unreachable!("engine games do not emit manual table views"),
            // The end shows what the human knows by then; the game is over.
            Status::Over { .. } | Status::Stopped => return None,
        };
        let det = Observation::new(s, Seat::P0).determinize(t, rng);
        let mut x = Scratch::new();
        let mut theirs = player_view(
            t,
            Observation::new(vellum_engine::view(&det, t, &mut x), Seat::P0),
            moment,
            view.stops,
            &history.iter().map(Relayout::relayout).collect::<Vec<_>>(),
        );
        // An opponent's activation still being paid by taps is held back, as a game
        // holds it back.
        hold_back_activation_being_paid(&mut theirs, &det);
        // What a cast taps and whom a blocker may block, played out on the redealt state.
        if let Some(d) = &d
            && d.player == Seat::P0
        {
            add_previews(&mut theirs, &det, t, d);
        }
        // Who won the opening flip, whether a cast can be taken back, and whether the
        // turn can, are the session's to say, not the position's. Copy `cancellable` before
        // `add_opening_state` because `Pay::open` reads it for Crew prompts.
        theirs.turn.flip_winner = view.turn.flip_winner;
        // Which cards entered exile this turn is the session's own record (`Game::note_exiled`);
        // the redealt state does not carry it. Exile is public, so nothing hidden is copied.
        for object in &mut theirs.objects {
            if let Some(shown) = view.objects.iter().find(|o| o.slot == object.slot) {
                object.entered_exile_this_turn = shown.entered_exile_this_turn;
            }
        }
        if let (Status::Deciding { decision: a }, Status::Deciding { decision: b }) =
            (&mut theirs.status, &view.status)
        {
            a.cancellable = b.cancellable;
            a.undo = b.undo;
            a.undo_depth = b.undo_depth;
        }
        // The state the prompt opens in, from the redealt state as well.
        let asked = d.as_ref().filter(|d| d.player == Seat::P0);
        add_opening_state(&mut theirs, &det, t, asked);
        assert_eq!(&theirs, view, "seed {seed}");
        return Some(view.events.len());
    }
    Some(0)
}

/// The open decision of a state either seat is deciding in.
fn open_decision<L: Layout>(s: &State<L>, t: &GameTable) -> Decision<L> {
    let mut s = s.clone();
    match next(&mut s, t, &mut Scratch::new(), &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("the game is over: {o:?}"),
    }
}

#[test]
fn the_game_keeps_the_agents_decisions_for_a_report() {
    let mut game = Game::new(&CARDS, &start(5, StopsSetting::SMART), SESSION).unwrap();
    let mut view = to_human(&mut game);
    for _ in 0..12 {
        if !matches!(view.status, Status::Deciding { .. }) {
            break;
        }
        view = play(&mut game, &view);
    }
    let moves = vellum_session::ai::latest(&game.agent_moves());
    assert!(!moves.is_empty(), "the agent decided by now");
    let log = game.replay().log.len();
    for m in &moves {
        assert!(usize::from(m.chosen) < m.candidates.len(), "{m:?}");
        assert!(m.candidates.iter().all(|c| !c.is_empty()), "{m:?}");
        assert!(m.log < log);
        // The random agent does not search.
        assert_eq!(m.search, None);
    }
    assert!(moves.windows(2).all(|w| w[0].log < w[1].log));
}
