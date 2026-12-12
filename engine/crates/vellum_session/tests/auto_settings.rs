//! The gameplay switches decide whether the human answers payments, trigger orders and the
//! choice among replacement effects.

use vellum_cards::CARDS;
use vellum_cards::names::{
    DANDAN, DOUBLING_SEASON, FOREST, HALIMAR_DEPTHS, HARDENED_SCALES, ISLAND, MAGICAL_HACK,
    MOUNTAIN, PLAINS, SCUTE_SWARM, STASIS, SVYELUNITE_TEMPLE, SWAMP, THE_WANDERING_EMPEROR,
};
use vellum_engine::card::Purpose;
use vellum_engine::{CardIx, Seat, TurnStep};
use vellum_scenario::{P0, P1, Scenario};
use vellum_session::checkpoint::Checkpoint;
use vellum_session::prompt::{ButtonId, ShapeBody};
use vellum_session::protocol::{Candidate, ObjectId, Side, ZoneName};
use vellum_session::replay::Entry;
use vellum_session::save::Kind;
use vellum_session::{Game, ReplayFile, Status, StopsSetting};

use crate::play::{Play, SESSION};

/// Starts the game from a turn checkpoint so the same position can be used by a live game and
/// an exact replay of its answers.
fn from_checkpoint(scenario: &Scenario, stops: StopsSetting) -> Play {
    let (table, state) = vellum_scenario::position(&CARDS, scenario).unwrap();
    let decks = [Seat::P0, Seat::P1].map(|seat| {
        let mut counts = std::collections::BTreeMap::new();
        for card in table.deck::<CardIx>(seat) {
            *counts.entry(table.def(card).name.to_owned()).or_insert(0u8) += 1;
        }
        counts
            .into_iter()
            .map(|(name, count)| (count, name))
            .collect()
    });
    let mut checkpoint = Checkpoint::of(&table, &state);
    // A checkpoint is restored before the turn begins. If the untap step is skipped, the
    // upkeep is the first step in the restored turn.
    if let Some(ordinal) = &mut checkpoint.ordinal {
        *ordinal = 1;
    }
    // The scenario puts its permanents onto the battlefield during the turn, so the position
    // records The Wandering Emperor as having entered this turn. The restored turn begins
    // after they entered, which a rebuilt board does not record.
    checkpoint.lingering = None;
    let file = ReplayFile {
        // Bootstrap from the seed so the game records the opening draw. Its own log is in
        // the current format and the tests replay it with the recorded outcomes.
        format_version: 2,
        legacy_waterbend: false,
        legacy_waterbend_mana: false,
        seed: 1,
        format: vellum_session::Format::CONSTRUCTED,
        decks: decks.into(),
        sideboards: Vec::new(),
        human: Some(0),
        agents: vec![(1, "random".to_owned())],
        stops,
        chooser: None,
        from: Some(Box::new(checkpoint)),
        log: Vec::new(),
        commit: None,
        stalls: Vec::new(),
    };
    let (game, view) = Game::replay_exactly(&CARDS, &file, SESSION).unwrap();
    Play { game, view }
}

fn start(scenario: &Scenario, stops: StopsSetting) -> Play {
    let mut play = from_checkpoint(scenario, stops);
    while play.view.turn.step != vellum_session::protocol::Step::PrecombatMain {
        play.choose(|c| *c == Candidate::Pass);
    }
    play
}

fn replays(play: &Play) {
    let file = play.game.replay();
    let (game, view) = Game::replay_exactly(&CARDS, file, SESSION).unwrap();
    assert_eq!(game.replay().log, file.log);
    assert_eq!(view.stops, play.view.stops);
    assert_eq!(view.turn, play.view.turn);
    assert_eq!(view.objects, play.view.objects);
    assert_eq!(view.stack, play.view.stack);
    let purpose = |status: &Status| match status {
        Status::Deciding { decision } => Some(decision.prompt.purpose),
        _ => None,
    };
    assert_eq!(purpose(&view.status), purpose(&play.view.status));
}

fn choose_dandan(play: &mut Play) {
    let dandan = play.named(DANDAN, ZoneName::Hand, Side::YOU)[0];
    play.choose(|c| matches!(c, Candidate::Cast { slot, .. } if *slot == dandan));
}

const DANDAN_CAST: Scenario = Scenario::new("Auto Tap")
    .at(3, P0, TurnStep::Upkeep)
    .hand(P0, &[DANDAN])
    .library(P0, &[ISLAND; 8])
    .library(P1, &[PLAINS; 8]);

#[test]
fn auto_tap_controls_a_single_payment_plan() {
    let scenario = DANDAN_CAST.battlefield(P0, &[ISLAND, ISLAND]);
    for auto_tap in [false, true] {
        let mut play = start(
            &scenario,
            StopsSetting {
                auto_tap,
                ..StopsSetting::SMART
            },
        );
        choose_dandan(&mut play);
        assert_eq!(play.decision().prompt.is(Purpose::Mana), !auto_tap);
        if !auto_tap {
            assert_eq!(play.decision().candidates.len(), 1);
            assert!(matches!(play.decision().prompt.body, ShapeBody::Pay { .. }));
            let islands = play.named(ISLAND, ZoneName::Battlefield, Side::YOU);
            assert!(islands.iter().all(|&slot| !play.object(slot).tapped));
            replays(&play);
            assert!(play.on(islands[0]).is_some());
            assert_eq!(play.on(islands[1]), None);
        }
        assert_eq!(
            play.named(DANDAN, ZoneName::Battlefield, Side::YOU).len(),
            1
        );
        replays(&play);
    }
}

#[test]
fn auto_tap_controls_multiple_plans_and_replays_a_switch_change() {
    // Sacrificing the Temple leaves the Island untapped for Magical Hack.
    let scenario = DANDAN_CAST
        .hand(P0, &[DANDAN, MAGICAL_HACK])
        .battlefield(P0, &[ISLAND, SVYELUNITE_TEMPLE]);
    for auto_tap in [false, true] {
        let mut play = start(
            &scenario,
            StopsSetting {
                auto_tap: !auto_tap,
                ..StopsSetting::SMART
            },
        );
        let stops = StopsSetting {
            auto_tap,
            ..StopsSetting::SMART
        };
        play.view = play.game.set_stops(stops).unwrap();
        choose_dandan(&mut play);
        assert_eq!(play.decision().prompt.is(Purpose::Mana), !auto_tap);
        if !auto_tap {
            assert_eq!(play.decision().candidates.len(), 2);
            assert_eq!(play.press(ButtonId::Auto), None);
        }
        assert!(
            play.game
                .replay()
                .log
                .iter()
                .any(|e| matches!(e, Entry::Stops(value) if *value == stops))
        );
        assert_eq!(
            play.game
                .replay()
                .log
                .iter()
                .any(|e| matches!(e, Entry::Auto(c)
                if c.what.as_ref().is_some_and(|w| w.kind == Kind::PaymentPlan))),
            auto_tap,
        );
        replays(&play);
    }
}

const LANDFALL: Scenario = Scenario::new("Auto Order Triggered Abilities")
    .at(3, P0, TurnStep::Upkeep)
    .hand(P0, &[HALIMAR_DEPTHS])
    .battlefield(P0, &[SCUTE_SWARM, SCUTE_SWARM])
    .library(P0, &[ISLAND, PLAINS, FOREST, MOUNTAIN, SWAMP])
    .library(P1, &[PLAINS; 8]);

fn play_halimar_depths(play: &mut Play) {
    let depths = play.named(HALIMAR_DEPTHS, ZoneName::Hand, Side::YOU)[0];
    play.choose(|c| matches!(c, Candidate::PlayLand { slot } if *slot == depths));
}

#[test]
fn auto_order_controls_the_order_of_simultaneous_triggers() {
    for auto_order in [false, true] {
        let mut play = start(
            &LANDFALL,
            StopsSetting {
                auto_order,
                ..StopsSetting::SMART
            },
        );
        play_halimar_depths(&mut play);
        assert_eq!(
            play.decision().prompt.is(Purpose::TriggerOrder),
            !auto_order
        );
        if !auto_order {
            let ShapeBody::Order { items } = &play.decision().prompt.body else {
                panic!("expected the Order Triggers prompt");
            };
            assert_eq!(items.len(), 3);
            replays(&play);
            assert_eq!(play.press(ButtonId::Confirm), None);
        }
        assert!(play.decision().prompt.is(Purpose::Arrange));
        replays(&play);
    }
}

#[test]
fn auto_order_can_change_while_the_order_prompt_is_open() {
    let mut play = start(
        &LANDFALL,
        StopsSetting {
            auto_order: false,
            ..StopsSetting::SMART
        },
    );
    play_halimar_depths(&mut play);
    assert!(play.decision().prompt.is(Purpose::TriggerOrder));
    play.view = play.game.set_stops(StopsSetting::SMART).unwrap();
    assert_eq!(play.decision().candidates.len(), 3);
    let chosen = play.decision().candidates[2].option.clone();
    play.choose(|c| *c == chosen);
    assert!(play.decision().prompt.is(Purpose::Arrange));
    replays(&play);
}

#[test]
fn auto_tap_can_change_while_a_resolving_ability_asks_for_mana() {
    const UPKEEP: Scenario = Scenario::new("Stasis upkeep")
        .at(3, P0, TurnStep::Upkeep)
        .battlefield(P0, &[STASIS, ISLAND])
        .library(P0, &[ISLAND; 8])
        .library(P1, &[PLAINS; 8]);
    let mut play = from_checkpoint(
        &UPKEEP,
        StopsSetting {
            auto_tap: false,
            ..StopsSetting::SMART
        },
    );
    while !play.decision().prompt.is(Purpose::UnlessPays) {
        play.choose(|c| *c == Candidate::Pass);
    }
    play.choose(|c| *c == Candidate::Yes);
    assert!(play.decision().prompt.is(Purpose::Mana));
    assert_eq!(play.decision().candidates.len(), 1);

    play.view = play.game.set_stops(StopsSetting::SMART).unwrap();
    replays(&play);
    let island = play.named(ISLAND, ZoneName::Battlefield, Side::YOU)[0];
    assert_eq!(play.on(island), None);
    assert!(play.object(island).tapped);
    assert_eq!(
        play.named(STASIS, ZoneName::Battlefield, Side::YOU).len(),
        1
    );
    replays(&play);
}

/// Hardened Scales and Doubling Season both apply to the +1/+1 counter The Wandering Emperor
/// puts on Scute Swarm, and their order changes the count: doubling first gives three, the
/// addition first gives four.
const TWO_REPLACEMENTS: Scenario = Scenario::new("Choose replacement effects")
    .at(3, P0, TurnStep::Upkeep)
    .battlefield(
        P0,
        &[
            HARDENED_SCALES,
            DOUBLING_SEASON,
            THE_WANDERING_EMPEROR,
            SCUTE_SWARM,
        ],
    )
    .library(P0, &[ISLAND; 8])
    .library(P1, &[PLAINS; 8]);

/// How many counters the object in `slot` has: here only +1/+1 counters.
fn counters(play: &Play, slot: ObjectId) -> i64 {
    play.object(slot).counters.iter().map(|c| c.count).sum()
}

/// Activates the Emperor's +1 at Scute Swarm and plays on until the replacement choice is open
/// or the ability has resolved.
fn grow_swarm(play: &mut Play) -> ObjectId {
    let emperor = play.named(THE_WANDERING_EMPEROR, ZoneName::Battlefield, Side::YOU)[0];
    let swarm = play.named(SCUTE_SWARM, ZoneName::Battlefield, Side::YOU)[0];
    play.choose(|c| matches!(c, Candidate::Activate { slot, ability: 1, .. } if *slot == emperor));
    while !play.decision().prompt.is(Purpose::Replace) && counters(play, swarm) == 0 {
        let has =
            |wanted: &Candidate| (play.decision().candidates.iter()).any(|c| c.option == *wanted);
        // "Up to one target creature" first asks how many targets.
        let one = Candidate::Number { n: 1 };
        let target = Candidate::Object { slot: swarm };
        if has(&target) {
            play.choose(|c| *c == target);
        } else if has(&one) {
            play.choose(|c| *c == one);
        } else {
            play.choose(|c| *c == Candidate::Pass);
        }
    }
    swarm
}

#[test]
fn auto_replacement_controls_the_choice_among_replacement_effects() {
    let mut first_count = None;
    for auto_replacement in [false, true] {
        let mut play = start(
            &TWO_REPLACEMENTS,
            StopsSetting {
                auto_replacement,
                ..StopsSetting::SMART
            },
        );
        let swarm = grow_swarm(&mut play);
        if auto_replacement {
            assert!(!play.decision().prompt.is(Purpose::Replace));
            assert!(
                play.game
                    .replay()
                    .log
                    .iter()
                    .any(|e| matches!(e, Entry::Auto(c)
                        if c.what.as_ref().is_some_and(|w| w.kind == Kind::ChooseObject)))
            );
            // The effect listed first applied, as the human's first candidate did.
            assert_eq!(Some(counters(&play, swarm)), first_count);
        } else {
            assert!(play.decision().prompt.is(Purpose::Replace));
            assert_eq!(play.decision().candidates.len(), 2);
            replays(&play);
            let first = play.decision().candidates[0].option.clone();
            play.choose(|c| *c == first);
            first_count = Some(counters(&play, swarm));
        }
        assert!(matches!(counters(&play, swarm), 3 | 4));
        replays(&play);
    }
}
