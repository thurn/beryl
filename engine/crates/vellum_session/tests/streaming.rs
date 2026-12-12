//! How a game streams to the human: a view as it starts, as each step begins and around each
//! of the agent's decisions, every event in exactly one of them, and the halts the smart stops
//! add where the engine would pass the human's priority for them.

use vellum_cards::CARDS;
use vellum_cards::decks::{fuzz_deck, test_deck, test_pairing};
use vellum_cards::names;
use vellum_engine::card::Purpose;
use vellum_engine::event::{Event, Reason};
use vellum_engine::{
    Choice, Format, GameTable, Large, Limits, Profile, Relayout, Replay, Scratch, Small, State,
    Step, apply, next,
};
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_search::Budget;
use vellum_session::protocol::{Candidate, GameEvent, Side, StackItem, Step as TurnStep, ZoneName};
use vellum_session::replay::Entry;
use vellum_session::{
    CandidateIndex, Game, PlayerView, Prepared, Seat, SessionId, StartGame, Status, StopsSetting,
    with_stops,
};

const SESSION: SessionId = SessionId(1);

fn owned(deck: &[(u8, &str)]) -> Vec<(u8, String)> {
    deck.iter().map(|&(n, name)| (n, name.to_owned())).collect()
}

fn start(seed: u64, decks: [Vec<(u8, String)>; 2], human: Seat, stops: StopsSetting) -> StartGame {
    StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed,
        decks: decks.into(),
        human: Some(human),
        agents: StartGame::others(2, Some(human), "random"),
        stops,
        sideboards: Vec::new(),
    }
}

/// A deck that never casts anything: no lands, and nothing free.
fn no_plays() -> Vec<(u8, String)> {
    owned(&[(40, "Thieving Skydiver")])
}

/// The scripted human's answer: a fixed pattern over the candidates, never the agent's stream.
fn answer(game: &mut Game, view: &PlayerView) {
    let Status::Deciding { decision } = &view.status else {
        return;
    };
    let n = decision.candidates.len() as u32;
    let index = CandidateIndex(((decision.id.seq * 7 + 3) % n) as u16);
    game.choose(game.answer(decision.id, index).unwrap());
}

/// Every view of a whole game, each with the engine events it reported.
fn play_out(game: &mut Game) -> Vec<(PlayerView, Vec<Event<Large>>)> {
    let mut views = Vec::new();
    while let Some(view) = game.next_view() {
        answer(game, &view);
        views.push((view, game.events()));
    }
    views
}

fn halt(view: &PlayerView) -> bool {
    matches!(&view.status, Status::Deciding { decision } if decision.halt)
}

/// A step the human is halted at, when the engine offers them nothing there.
fn halting_step(view: &PlayerView) -> bool {
    view.turn.step == TurnStep::PrecombatMain && view.turn.active == Side::YOU
}

#[test]
fn the_first_view_comes_before_the_agent_decides_anything() {
    let mut thinking = 0;
    for seed in 0..8 {
        let human = if seed % 2 == 0 { Seat::P0 } else { Seat::P1 };
        let decks = [owned(test_deck(seed).list), owned(test_deck(seed).list)];
        let mut game = Game::new(
            &CARDS,
            &start(seed, decks, human, StopsSetting::SMART),
            SESSION,
        )
        .unwrap();
        let first = game.next_view().unwrap();
        assert!(
            game.replay().log.is_empty(),
            "seed {seed}: a decision before the first view"
        );
        match first.status {
            Status::Thinking => thinking += 1,
            Status::Deciding { .. } => {}
            status => panic!("seed {seed}: the game starts {status:?}"),
        }
    }
    assert!(thinking > 0, "the agent never chose to play or draw");
}

#[test]
fn each_step_and_each_agent_decision_has_a_view_and_each_event_one_view() {
    for seed in 0..4 {
        let stops = if seed % 2 == 0 {
            StopsSetting::SMART
        } else {
            StopsSetting::EXACT
        };
        // Fuzz decks reach the most cards; the fixed decks' games are long enough to need many
        // steps' views.
        let fixed = seed >= 2;
        let decks = if fixed {
            test_pairing(seed).map(|d| owned(d.list))
        } else {
            [owned(&fuzz_deck(seed)), owned(&fuzz_deck(seed ^ 1 << 40))]
        };
        let game_start = start(seed, decks, Seat::P0, stops);
        let mut game = Game::new(&CARDS, &game_start, SESSION).unwrap();
        let views = play_out(&mut game);
        assert!(matches!(
            views.last().unwrap().0.status,
            Status::Over { .. }
        ));

        // The agent's decisions are the engine's that the human did not answer.
        let log = &game.replay().log;
        let choices = log.iter().filter(|e| matches!(e, Entry::Choice(_))).count();
        let human = views
            .iter()
            .filter(|(v, _)| matches!(v.status, Status::Deciding { .. }) && !halt(v))
            .count();
        let thinking = views
            .iter()
            .filter(|(v, _)| v.status == Status::Thinking)
            .count();
        assert_eq!(
            thinking,
            choices - human,
            "seed {seed}: a view for each agent decision"
        );

        // A view shows each step as it begins, and only then does the step change.
        let mut began_steps = 0;
        for pair in views.windows(2) {
            let [(before, _), (view, events)] = pair else {
                unreachable!()
            };
            let began = view.status == Status::Playing || halt(view);
            // CR 514.3a: if a triggered ability or state-based action occurred during cleanup,
            // another cleanup step begins in the same turn with its own `StepBegins` event.
            let cleanup_again = view.turn.step == TurnStep::Cleanup
                && events.iter().any(|e| matches!(e, Event::StepBegins { .. }));
            let moved = (before.turn.number, before.turn.step)
                != (view.turn.number, view.turn.step)
                || cleanup_again;
            if matches!(view.status, Status::Over { .. }) {
                continue;
            }
            assert_eq!(
                began, moved,
                "seed {seed}: {:?} at {:?}",
                view.status, view.turn
            );
            // A subgame's first view is at turn 0, before any step of it has begun, and the
            // view after it ends returns to the step the spell that started it resolves in, with
            // the subgame's `Win` among its events. Neither shows a step beginning.
            let subgame_boundary =
                view.turn.number == 0 || events.iter().any(|e| matches!(e, Event::Win { .. }));
            if began && !subgame_boundary {
                began_steps += 1;
                assert!(
                    events.iter().any(|e| matches!(e, Event::StepBegins { .. })),
                    "seed {seed}: a step's view without its beginning"
                );
            }
        }
        assert!(
            !fixed || began_steps > 50,
            "seed {seed}: only {began_steps} steps"
        );

        // The views' events, in order, are the game's.
        let streamed: Vec<Event<Large>> =
            views.iter().flat_map(|(_, e)| e.iter().cloned()).collect();
        assert_eq!(
            streamed,
            events_of(&game_start, log, game.large().is_some()),
            "seed {seed}"
        );
    }
}

/// The human's turn, with Jace, Vryn's Prodigy untapped, two cards in hand to discard from and lands to draw.
const LOOTER: Scenario = Scenario::new("looter")
    .at(3, P0, vellum_engine::TurnStep::PrecombatMain)
    .permanents(P0, &[Permanent::new(names::JACE_VRYNS_PRODIGY)])
    .hand(P0, &[names::ISLAND, names::PLAINS])
    .library(P0, &[names::ISLAND; 10])
    .library(P1, &[names::ISLAND; 10]);

/// A loot asks for its discard with the card it drew in hand
/// ([CR 608.2c](https://yawgatog.com/resources/magic-rules/#R6082c): "The controller of the
/// spell or ability follows its instructions in the order written"): the view that asks it
/// reports the draw, and the views after it report the discard but not the draw again.
#[test]
fn a_loot_reports_its_draw_before_it_asks_for_the_discard() {
    let (table, state) = vellum_scenario::position(&CARDS, &LOOTER).unwrap();
    let greedy = vellum_search::agent("greedy").unwrap();
    let mut game = Game::prepared(
        Prepared {
            agents: Prepared::across(Seat::P0, (greedy.new)(&table, 2, Budget::DEFAULT)),
            stand_in: (greedy.new)(&table, 3, Budget::DEFAULT),
            scripted: false,
            hand_over: None,
            table,
            state,
            human: Seat::P0,
            stops: StopsSetting::SMART,
        },
        SESSION,
    );
    let looting = |view: &PlayerView| {
        matches!(&view.status, Status::Deciding { decision }
            if decision.prompt.is(Purpose::Discard)
                && matches!(&decision.resolving,
                    Some(StackItem::Ability { name, .. }) if name == names::JACE_VRYNS_PRODIGY))
    };
    let draws = |events: &[Event<Large>]| {
        events
            .iter()
            .filter(|e| matches!(e, Event::Draw { player, .. } if *player == Seat::P0))
            .count()
    };
    let mut before: Option<PlayerView> = None;
    let loot = loop {
        let view = game.next_view().expect("the game reaches Jace's loot");
        if looting(&view) {
            break view;
        }
        // The human activates Jace when they can; the stand-in answers anything else.
        let activate = match &view.status {
            Status::Deciding { decision } => decision
                .candidates
                .iter()
                .position(|c| matches!(c.option, Candidate::Activate { .. }))
                .map(|i| (decision.id, i)),
            _ => None,
        };
        before = Some(view);
        match activate {
            Some((id, i)) => game.choose(game.answer(id, CandidateIndex(i as u16)).unwrap()),
            None => {
                game.answer_by_stand_in();
            }
        }
    };
    assert_eq!(draws(&game.events()), 1, "the draw comes with the question");
    let slot = *before.unwrap().players.you().library.last().unwrap();
    assert!(loot.events.iter().any(|e| matches!(
        e,
        GameEvent::Draw { player: Side::YOU, cards: 1, slots: Some(slots) } if slots == &[slot]
    )));
    assert!(
        loot.objects
            .iter()
            .any(|o| o.slot == slot && o.zone == ZoneName::Hand)
    );
    game.answer_by_stand_in();
    let after = game.next_view().unwrap();
    assert!(!looting(&after));
    assert_eq!(draws(&game.events()), 0, "the draw is not reported again");
    assert!(game.events().iter().any(|e| matches!(
        e,
        Event::ZoneChange {
            reason: Reason::Discard,
            ..
        }
    )));
}

/// Every event of the game `log` records, played on the engine alone.
fn events_of(begin: &StartGame, log: &[Entry], widened: bool) -> Vec<Event<Large>> {
    let decks: Vec<_> = (begin.decks.iter())
        .map(|deck| {
            deck.iter()
                .map(|(n, name)| (*n, CARDS.get(name).unwrap().name))
                .collect::<Vec<_>>()
        })
        .collect();
    let t = GameTable::new(
        Format::CONSTRUCTED,
        &CARDS,
        [decks[0].as_slice(), decks[1].as_slice()],
    )
    .unwrap();
    let profile = with_stops(Profile::SMART, begin.stops, begin.human.unwrap());
    let mut s = State::new(&t, begin.seed, profile).unwrap();
    let mut choices = log.iter().filter_map(|e| match e {
        Entry::Choice(c) | Entry::Auto(c) => Some(Choice(c.index)),
        _ => None,
    });
    // The session plays in `Small` until a capacity runs out, and `Large` merges identical
    // tokens into stacks where `Small` creates them one by one, so a game that never widened is
    // replayed in `Small` to report the same events. A widened game is replayed in `Large` from
    // its start, which reports the same events as the session only where no token was created
    // before it widened.
    if !widened {
        let mut x = Scratch::<Small>::recording();
        while let Step::Decide(_) = next(&mut s, &t, &mut x, &mut Replay) {
            apply(&mut s, &t, &mut x, &mut Replay, choices.next().unwrap());
        }
        assert_eq!(choices.next(), None);
        return x.events.drain().map(|e| e.relayout()).collect();
    }
    let mut s = s.widen();
    let mut x = Scratch::<Large>::recording();
    while let Step::Decide(_) = next(&mut s, &t, &mut x, &mut Replay) {
        apply(&mut s, &t, &mut x, &mut Replay, choices.next().unwrap());
    }
    assert_eq!(choices.next(), None);
    x.events.drain().collect()
}

#[test]
fn smart_stops_halt_a_human_with_no_plays_at_their_main_phase_only() {
    let decks = [no_plays(), owned(test_deck(3).list)];
    let game_start = start(3, decks, Seat::P0, StopsSetting::SMART);
    let mut game = Game::new(&CARDS, &game_start, SESSION).unwrap();
    let mut views = Vec::new();
    let mut resumed = 0;
    while let Some(view) = game.next_view() {
        if halt(&view) && resumed < 3 {
            // A replay cut at a halt resumes there.
            let (_, again) = Game::from_replay(&CARDS, game.replay(), SESSION).unwrap();
            assert_eq!(again, view);
            resumed += 1;
        }
        answer(&mut game, &view);
        views.push(view);
    }
    let mains = views.iter().filter(|v| halt(v)).count();
    assert!(mains >= 3, "{mains} halts");
    for view in &views {
        let began = view.status == Status::Playing || halt(view);
        assert_eq!(
            halt(view),
            began && halting_step(view),
            "a halt where none belongs, or none where one does, at {:?}",
            view.turn
        );
    }
    let (_, last) = Game::from_replay(&CARDS, game.replay(), SESSION).unwrap();
    assert_eq!(&last, views.last().unwrap());
}

#[test]
fn exact_stops_halt_nowhere() {
    let decks = [no_plays(), owned(test_deck(3).list)];
    let mut game = Game::new(
        &CARDS,
        &start(3, decks, Seat::P0, StopsSetting::EXACT),
        SESSION,
    )
    .unwrap();
    let views = play_out(&mut game);
    assert!(views.len() > 100);
    assert!(views.iter().all(|(v, _)| !halt(v)));
}

#[test]
fn a_human_who_can_play_stops_at_their_main_phase() {
    for seed in 0..3 {
        let decks = [owned(test_deck(seed).list), owned(test_deck(seed).list)];
        let mut game = Game::new(
            &CARDS,
            &start(seed, decks, Seat::P1, StopsSetting::SMART),
            SESSION,
        )
        .unwrap();
        let views: Vec<PlayerView> = play_out(&mut game).into_iter().map(|(v, _)| v).collect();
        let mut stops = 0;
        for (i, view) in views.iter().enumerate() {
            let began = view.status == Status::Playing || halt(view);
            if !(began && halting_step(view)) {
                continue;
            }
            // The human decides in this step before the agent does: a halt, or the engine's
            // own decision.
            let first = views[i..]
                .iter()
                .find(|v| {
                    v.status == Status::Thinking || matches!(v.status, Status::Deciding { .. })
                })
                .unwrap();
            assert!(
                matches!(first.status, Status::Deciding { .. })
                    && (first.turn.number, first.turn.step) == (view.turn.number, view.turn.step)
                    || halt(view),
                "seed {seed}: the human was not stopped at {:?}",
                view.turn
            );
            stops += 1;
        }
        assert!(stops > 4, "seed {seed}: only {stops} stops");
    }
}

#[test]
fn a_player_game_lifts_the_decision_and_turn_budgets() {
    for stops in [StopsSetting::SMART, StopsSetting::EXACT] {
        for human in [Seat::P0, Seat::P1] {
            let limits = with_stops(Profile::SMART, stops, human).limits;
            assert_eq!(limits, Limits::PLAYER);
            assert_eq!(limits.decisions_per_turn, u16::MAX);
            assert_eq!(limits.turns, u16::MAX);
        }
    }
}
