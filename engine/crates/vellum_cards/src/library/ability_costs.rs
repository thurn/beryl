//! Scenarios for a static ability that makes other sources' activated abilities cost less:
//! a cost reduction in the total cost of each activation
//! ([CR 601.2f](https://yawgatog.com/resources/magic-rules/#R6012f)): "The total cost is the
//! mana cost or alternative cost (as determined in rule 601.2b), plus all additional costs and
//! cost increases, and minus all cost reductions."

use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, THEM, advance_to};

use crate::names;

const POWER: &str = names::POWER_ARTIFACT;
const TOME: &str = names::JAYEMDAE_TOME;
const MILLSTONE: &str = names::MILLSTONE;

/// Power Artifact's reduction of what the enchanted artifact's activated abilities cost, and
/// its floor of one mana.
pub const SCENARIOS: &[Scenario] = &[
    // Power Artifact takes {2} off the {4} that Jayemdae Tome's ability costs, so two of P0's
    // Islands pay for it, and all four are tapped once Power Artifact's own {U}{U} is paid.
    Scenario::new("Power Artifact makes the enchanted artifact's ability cost {2} less")
        .interaction(&[TOME])
        .battlefield(
            P0,
            &[
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                names::ISLAND,
                TOME,
            ],
        )
        .hand(P0, &[POWER])
        .library(P0, &[names::ISLAND, names::ISLAND])
        .actions(&[
            ME.casts(POWER),
            Resolve,
            ME.activates(TOME, 0),
            Resolve,
            ME.tapped(names::ISLAND, 4),
            ME.has(Zone::Hand, names::ISLAND, 1),
        ]),
    // The floor: Millstone's {2} less {2} would be nothing, and Power Artifact leaves {1}. P1's
    // Power Artifact on P0's Millstone reduces the cost of P0's activation on P0's next turn:
    // the reduction is of the enchanted artifact's abilities, whoever activates them.
    Scenario::new("Power Artifact can't reduce an ability's cost to less than one mana")
        .interaction(&[MILLSTONE])
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[names::ISLAND, names::ISLAND, MILLSTONE])
        .hand(P0, &[names::ISLAND])
        .battlefield(P1, &[names::ISLAND, names::ISLAND])
        .hand(P1, &[POWER])
        .library(P0, &[names::ISLAND, names::ISLAND])
        .library(P1, &[names::ISLAND, names::ISLAND, names::ISLAND])
        .actions(&[
            THEM.casts(POWER),
            Resolve,
            advance_to(3, TurnStep::PrecombatMain),
            ME.activates(MILLSTONE, 0),
            ME.targets_player(THEM),
            Resolve,
            THEM.has(Zone::Graveyard, names::ISLAND, 2),
            // The Island in P0's hand keeps P0's priority a decision once the ability resolves.
            ME.tapped(names::ISLAND, 1),
        ]),
];
