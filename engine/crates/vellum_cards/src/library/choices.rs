//! Choices made while a spell or ability resolves
//! ([CR 608.2d](https://yawgatog.com/resources/magic-rules/#R6082d)).

use vellum_engine::state::CounterKind;
use vellum_engine::{DecisionKind, Zone};
use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Pick, Scenario};
use vellum_scenario_types::{Counters, ME, Resolve, THEM};

use crate::{names, props};

const SPELLBINDER: &str = names::ELITE_SPELLBINDER;

/// A player who may choose a card may choose none, and then nothing is done to any
/// ([CR 608.2d](https://yawgatog.com/resources/magic-rules/#R6082d)): "If an effect of a
/// spell or ability offers any choices other than choices already made as part of casting
/// the spell, activating the ability, or otherwise putting the spell or ability on the
/// stack, the player announces these while applying the effect."
pub const SCENARIOS: &[Scenario] = &[Scenario::new("A player who may choose a card chooses none")
    .hand(P0, &[SPELLBINDER])
    .permanents(P0, &[Permanent::new(names::PLAINS); 3])
    .library(P0, &[names::PLAINS])
    .hand(P1, &[props::ARTIFACT.card, names::ISLAND])
    .library(P1, &[names::ISLAND])
    .actions(&[
        Action::cast(P0, SPELLBINDER),
        Action::Resolve,
        Action::Resolve,
        Action::answer(P0, DecisionKind::YesNo, Pick::No),
        Action::assert(Assertion::Count {
            player: P1,
            zone: Zone::Hand,
            card: Some(props::ARTIFACT.card),
            count: 1,
        }),
        Action::assert(Assertion::Count {
            player: P1,
            zone: Zone::Exile,
            card: None,
            count: 0,
        }),
    ])];

/// A player may pay any amount of their energy as an effect resolves, from none to all of it
/// ([CR 107.1c](https://yawgatog.com/resources/magic-rules/#R1071c)): "If a rule or ability
/// instructs a player to choose “any number,” that player may choose any positive number or
/// zero." What follows reads the amount paid: Wrath of the Skies with X = 3 and 2 of the 3
/// energy paid destroys the mana value 0 and 2 permanents and keeps the mana value 3 one.
pub const PAY_ANY_COUNTERS: &[Scenario] = &[
    Scenario::new("Wrath of the Skies pays part of its energy and sweeps up to that mana value")
        .hand(P0, &[names::WRATH_OF_THE_SKIES])
        .permanents(P0, &[Permanent::new(names::PLAINS); 5])
        .battlefield(
            P1,
            &[names::ORNITHOPTER, names::GRIZZLY_BEARS, names::HIRED_BLADE],
        )
        .actions(&[
            ME.casts(names::WRATH_OF_THE_SKIES),
            ME.answers(DecisionKind::X, Pick::Number { n: 3 }),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
            ME.player_counters(CounterKind::Energy, 1),
            THEM.controls(names::ORNITHOPTER, 0),
            THEM.controls(names::GRIZZLY_BEARS, 0),
            THEM.controls(names::HIRED_BLADE, 1),
        ]),
    Scenario::new("Wrath of the Skies can pay 33 of 129 energy")
        .hand(P0, &[names::WRATH_OF_THE_SKIES])
        .permanents(P0, &[Permanent::new(names::PLAINS); 3])
        .player_counters(
            P0,
            &[Counters {
                kind: CounterKind::Energy,
                count: 128,
            }],
        )
        .battlefield(P1, &[names::GRIZZLY_BEARS])
        .actions(&[
            ME.casts(names::WRATH_OF_THE_SKIES),
            ME.answers(DecisionKind::X, Pick::Number { n: 1 }),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 33 }),
            ME.player_counters(CounterKind::Energy, 96),
            THEM.controls(names::GRIZZLY_BEARS, 0),
        ]),
];
