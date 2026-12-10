// Generated from the card store by `just card header`: notes go below the end marker.
//! Volcanic Villain {2}{R}
//! Creature — Elemental Villain, 3/2
//!
//! Haste
//! Power-up — {5}{R}: Put two +1/+1 counters on this creature. (Activate each power-up ability only
//! once. Reduce the cost by its mana cost if it entered this turn.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VolcanicVillain
    .keywords(Keywords::HASTE)
    .abilities(&[Ability::activated(Cost::mana(mana("{5}{R}")))
        .effect(&add_counters(this(), CounterKind::PlusOne, 2))
        .power_up()])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VILLAIN: &str = Card::VolcanicVillain;
    const MOUNTAIN: &str = Card::Mountain;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Power-up costs {3} the turn Volcanic Villain entered, and works once")
            .hand(P0, &[VILLAIN])
            .battlefield(P0, &[MOUNTAIN; 6])
            .actions(&[
                ME.casts(VILLAIN),
                Resolve,
                ME.activates(VILLAIN, 0),
                Resolve,
                ME.counters(VILLAIN, CounterKind::PlusOne, 2),
                ME.tapped(MOUNTAIN, 6),
                ME.can_activate(VILLAIN, false),
            ]),
        Scenario::new("Power-up costs {5}{R} on a turn after Volcanic Villain entered")
            .battlefield(
                P0,
                &[VILLAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN],
            )
            .library(P0, &[MOUNTAIN, MOUNTAIN])
            .library(P1, &[MOUNTAIN, MOUNTAIN])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Upkeep),
                ME.can_activate(VILLAIN, false),
            ]),
        Scenario::new("Volcanic Villain powers up for {5}{R} on a later turn")
            .battlefield(
                P0,
                &[
                    VILLAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN,
                ],
            )
            .library(P0, &[MOUNTAIN, MOUNTAIN])
            .library(P1, &[MOUNTAIN, MOUNTAIN])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Upkeep),
                ME.activates(VILLAIN, 0),
                Resolve,
                ME.counters(VILLAIN, CounterKind::PlusOne, 2),
                ME.tapped(MOUNTAIN, 6),
                ME.can_activate(VILLAIN, false),
            ]),
    ];
}
