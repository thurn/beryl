// Generated from the card store by `just card header`: notes go below the end marker.
//! Stormblood Berserker {1}{R}
//! Creature — Human Berserker, 1/1
//!
//! Bloodthirst 2 (If an opponent was dealt damage this turn, this creature enters with two +1/+1
//! counters on it.)
//! Menace (This creature can't be blocked except by two or more creatures.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::StormbloodBerserker
    .keywords(Keywords::MENACE)
    .abilities(&[Ability::bloodthirst(2)])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BERSERKER: &str = Card::StormbloodBerserker;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Stormblood Berserker cast before any damage enters as a 1/1")
            .hand(P0, &[BERSERKER])
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .actions(&[
                ME.casts(BERSERKER),
                Resolve,
                ME.pt(BERSERKER, 1, 1),
                ME.counters(BERSERKER, CounterKind::PlusOne, 0),
            ]),
        Scenario::new(
            "Stormblood Berserker cast after combat damage to the opponent enters as a 3/3",
        )
        .hand(P0, &[BERSERKER])
        .battlefield(P0, &[Card::Mountain, Card::Mountain, Prop::Vanilla])
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(Prop::Vanilla),
            advance_to(1, TurnStep::PostcombatMain),
            THEM.life(18),
            ME.casts(BERSERKER),
            Resolve,
            ME.pt(BERSERKER, 3, 3),
            ME.counters(BERSERKER, CounterKind::PlusOne, 2),
        ]),
    ];
}
