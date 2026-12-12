// Generated from the card store by `just card header`: notes go below the end marker.
//! Topan Freeblade {1}{W}
//! Creature — Human Soldier, 2/2
//!
//! Vigilance (Attacking doesn't cause this creature to tap.)
//! Renown 1 (When this creature deals combat damage to a player, if it isn't renowned, put a +1/+1
//! counter on it and it becomes renowned.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::TopanFreeblade
    .keywords(Keywords::VIGILANCE)
    .abilities(&[Ability::renown(1)])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TOPAN: &str = Card::TopanFreeblade;

    pub const SCENARIOS: &[Scenario] = &[
        // Unblocked, it deals combat damage to a player and becomes a renowned 3/3. The next
        // unblocked attack puts nothing more on it (the trigger's "if it isn't renowned").
        Scenario::new("Topan Freeblade becomes renowned once and not again")
            .at(1, P0, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[TOPAN])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Island; 4])
            .actions(&[
                ME.attacks_with(TOPAN),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(18),
                ME.counters(TOPAN, CounterKind::PlusOne, 1),
                ME.pt(TOPAN, 3, 3),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(TOPAN),
                advance_to(3, TurnStep::EndOfCombat),
                THEM.life(15),
                ME.counters(TOPAN, CounterKind::PlusOne, 1),
                ME.pt(TOPAN, 3, 3),
            ]),
        // Ruling: a creature that leaves and returns is a new object, so it is not renowned and
        // can become renowned again.
        Scenario::new("Topan Freeblade can become renowned again after it returns")
            .at(1, P0, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[TOPAN, Card::Plains, Card::Plains])
            .hand(P1, &[Prop::Removal])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .library(P0, &[Card::Plains; 6])
            .library(P1, &[Card::Island; 6])
            .actions(&[
                THEM.passes(),
                ME.attacks_with(TOPAN),
                advance_to(1, TurnStep::EndOfCombat),
                ME.counters(TOPAN, CounterKind::PlusOne, 1),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Prop::Removal),
                ME.has(Zone::Hand, TOPAN, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(TOPAN),
                Resolve,
                ME.pt(TOPAN, 2, 2),
                advance_to(5, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(TOPAN),
                advance_to(5, TurnStep::EndOfCombat),
                ME.counters(TOPAN, CounterKind::PlusOne, 1),
                ME.pt(TOPAN, 3, 3),
            ]),
    ];
}
