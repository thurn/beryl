//! Earthbend ([CR 701.66](https://yawgatog.com/resources/magic-rules/#R70166)).

use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{Action, Assertion, P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, stack};

use crate::names;

const LESSON: &str = names::EARTHBENDING_LESSON;

/// Earthbending Lesson makes one of four Forests a 0/0 creature with four +1/+1 counters. By
/// the caster's next turn the Forests have untapped, and the opponent removes the creature, the
/// only one, so neither spell asks for its target.
const fn earthbent(
    title: &'static str,
    removal: &'static [&'static str],
    lands: &'static [&'static str],
) -> Scenario {
    Scenario::new(title)
        .interaction(removal)
        .battlefield(P0, &[names::FOREST; 4])
        .hand(P0, &[LESSON])
        .library(P0, &[names::ISLAND; 2])
        .battlefield(P1, lands)
        .hand(P1, removal)
        .library(P1, lands)
}

/// Earthbend's delayed ability ([CR 701.66a](https://yawgatog.com/resources/magic-rules/#R70166a)):
/// "When that land dies or is put into exile, return it to the battlefield tapped under your
/// control." A land exiled comes back tapped, as a land and no longer a creature; one returned
/// to its owner's hand stays there.
pub const SCENARIOS: &[Scenario] = &[
    earthbent(
        "An earthbent land that is exiled returns to the battlefield tapped",
        &[names::UNMAKE],
        &[names::PLAINS; 3],
    )
    .actions(&[
        ME.casts(LESSON),
        Resolve,
        Action::AdvanceTo {
            turn: 3,
            step: TurnStep::PrecombatMain,
        },
        ME.tapped(names::FOREST, 0),
        ME.passes(),
        // With nothing to do but pass, both players let Unmake and then the return resolve.
        THEM.casts(names::UNMAKE),
        stack(0),
        ME.has(Zone::Exile, names::FOREST, 0),
        ME.controls(names::FOREST, 4),
        ME.tapped(names::FOREST, 1),
        Action::assert(Assertion::Creature {
            player: P0,
            card: names::FOREST,
            creature: false,
        }),
    ]),
    earthbent(
        "An earthbent land returned to its owner's hand stays there",
        &[names::UNSUBSTANTIATE],
        &[names::ISLAND; 3],
    )
    .actions(&[
        ME.casts(LESSON),
        Resolve,
        Action::AdvanceTo {
            turn: 3,
            step: TurnStep::PrecombatMain,
        },
        ME.passes(),
        THEM.casts(names::UNSUBSTANTIATE),
        stack(0),
        ME.has(Zone::Hand, names::FOREST, 1),
        ME.controls(names::FOREST, 3),
    ]),
];
