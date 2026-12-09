//! Bolster ([CR 701.39](https://yawgatog.com/resources/magic-rules/#R70139)).

use vellum_engine::state::CounterKind;
use vellum_scenario::{P0, Scenario};
use vellum_scenario_types::{ME, Resolve};

use crate::{names, props};

const SCAVENGER: &str = names::SANDSTEPPE_SCAVENGER;

/// Bolster chooses among the creatures tied for the least toughness, and the bolstering
/// creature itself can be the one ([CR 701.39a](https://yawgatog.com/resources/magic-rules/#R70139a)):
/// "Choose a creature you control with the least toughness or tied for least toughness among
/// creatures you control." The choice is made as the trigger resolves, and is no target.
pub const SCENARIOS: &[Scenario] = &[
    Scenario::new("Bolster puts the counters on the tied creature its controller chooses")
        .hand(P0, &[SCAVENGER])
        .battlefield(
            P0,
            &[
                props::FLIER.card,
                props::VANILLA.card,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::FOREST,
            ],
        )
        .actions(&[
            ME.casts(SCAVENGER),
            Resolve,
            Resolve,
            ME.picks(props::VANILLA.card),
            ME.counters(props::VANILLA.card, CounterKind::PlusOne, 2),
            ME.counters(props::FLIER.card, CounterKind::PlusOne, 0),
            ME.counters(SCAVENGER, CounterKind::PlusOne, 0),
        ]),
    Scenario::new("Bolster puts the counters on the bolstering creature with the least toughness")
        .hand(P0, &[SCAVENGER])
        .battlefield(
            P0,
            &[
                props::GREEN_WHITE_CREATURE.card,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::FOREST,
            ],
        )
        .actions(&[
            ME.casts(SCAVENGER),
            Resolve,
            Resolve,
            ME.counters(SCAVENGER, CounterKind::PlusOne, 2),
            ME.pt(SCAVENGER, 4, 4),
            ME.counters(props::GREEN_WHITE_CREATURE.card, CounterKind::PlusOne, 0),
        ]),
];
