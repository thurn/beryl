//! Scenarios for an activated ability whose effect reads what its cost took
//! ([CR 608.2k](https://yawgatog.com/resources/magic-rules/#R6082k)): "If an ability's effect
//! refers to a specific untargeted object that has been previously referred to by that
//! ability's cost or trigger condition, it still affects that object even if the object has
//! changed characteristics." A sacrificed creature is read as it last existed on the
//! battlefield (CR 608.2h).

use vellum_scenario::{P0, Scenario};
use vellum_scenario_types::{ME, Resolve};

use crate::{names, props};

const MIREN: &str = names::MIREN_THE_MOANING_WELL;
const GROWTH: &str = names::GIANT_GROWTH;
const BEARS: &str = props::GREEN_CREATURE.card;

/// Miren's "You gain life equal to the sacrificed creature's toughness".
pub const SCENARIOS: &[Scenario] = &[
    // Giant Growth makes the 2/2 a 5/5 until end of turn. Sacrificed, it is a 2/2 card in the
    // graveyard, but the life gained is its toughness as it last existed: 5.
    Scenario::new("Miren gains the sacrificed creature's last known toughness")
        .interaction(&[GROWTH])
        .battlefield(
            P0,
            &[
                MIREN,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                names::FOREST,
                BEARS,
            ],
        )
        .hand(P0, &[GROWTH])
        .actions(&[
            ME.casts(GROWTH),
            Resolve,
            ME.pt(BEARS, 5, 5),
            ME.activates(MIREN, 1),
            Resolve,
            ME.life(25),
        ]),
];
