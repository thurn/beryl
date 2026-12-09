//! Life ([CR 119](https://yawgatog.com/resources/magic-rules/#R119)).

use vellum_engine::TurnStep;
use vellum_scenario::{P0, P1, Permanent, Scenario};

use vellum_scenario_types::{ME, THEM, advance_to};

use crate::names;

/// A player who can't gain life gains none from lifelink, and the damage is still dealt
/// ([CR 119.7](https://yawgatog.com/resources/magic-rules/#R1197)): "If an effect says that a
/// player can't gain life, that player can't make an exchange such that the player's life
/// total would become higher". Below 7 life, Griselbrand's ability is not offered, so no
/// priority interrupts combat, and the life totals are read at the opponent's next turn.
pub const CANT_GAIN_LIFE: &[Scenario] =
    &[
        Scenario::new("A player who can't gain life gains nothing from lifelink")
            .interaction(&[names::GRISELBRAND])
            .battlefield(P0, &[names::GRISELBRAND])
            .life(P0, 6)
            .permanents(P1, &[Permanent::new(names::RAMPAGING_FEROCIDON).tapped()])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(names::GRISELBRAND),
                THEM.life(13),
                ME.life(6),
            ]),
    ];
