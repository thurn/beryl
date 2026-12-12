//! Exert ([CR 701.43](https://yawgatog.com/resources/magic-rules/#R70143)).

use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, THEM, advance_to};

use crate::names;

/// Glorybringer attacks and is exerted as it is declared
/// ([CR 701.43d](https://yawgatog.com/resources/magic-rules/#R70143d)): "“You may exert [this
/// creature] as it attacks” is an optional cost to attack". Its linked ability deals 4 damage
/// to Craw Wurm, a 6/4, before blockers are declared, and the Wurm dies. Exerted, Glorybringer
/// stays tapped through its controller's next untap step, in turn 3
/// ([CR 701.43a](https://yawgatog.com/resources/magic-rules/#R70143a)): "To exert a permanent,
/// you choose to have it not untap during your next untap step." The untap step of turn 5
/// untaps it as usual.
pub const SCENARIOS: &[Scenario] =
    &[
        Scenario::new("Glorybringer exerts, kills a 6/4 and skips one untap step")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[names::GLORYBRINGER])
            .battlefield(P1, &[names::CRAW_WURM])
            .library(P0, &[names::MOUNTAIN; 3])
            .library(P1, &[names::MOUNTAIN; 3])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(names::GLORYBRINGER),
                ME.yes(),
                THEM.has(Zone::Graveyard, names::CRAW_WURM, 1),
                ME.tapped(names::GLORYBRINGER, 1),
                advance_to(3, TurnStep::Upkeep),
                ME.tapped(names::GLORYBRINGER, 1),
                advance_to(5, TurnStep::Upkeep),
                ME.tapped(names::GLORYBRINGER, 0),
            ]),
    ];
