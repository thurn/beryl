// Generated from the card store by `just card header`: notes go below the end marker.
//! Kalonian Hydra {3}{G}{G}
//! Creature — Hydra, 0/0
//!
//! Trample
//! This creature enters with four +1/+1 counters on it.
//! Whenever this creature attacks, double the number of +1/+1 counters on each creature you
//! control.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::KalonianHydra
    .keywords(Keywords::TRAMPLE)
    .abilities(&[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::PlusOne,
            &Amount::Fixed(4),
        )),
        whenever_attacks(&double_counters(
            permanents(creature_you_control()),
            CounterKind::PlusOne,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 701.10e: doubling counters puts that many additional counters on the creature.
        Scenario::new("Doubling Season makes Hydra enter with eight and attack with 24 counters")
            .interaction(&[Card::DoublingSeason])
            .battlefield(
                P0,
                &[
                    Card::DoublingSeason,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .hand(P0, &[Card::KalonianHydra])
            .life(P1, 100)
            .library(P0, &[Card::Forest; 10])
            .library(P1, &[Card::Forest; 10])
            .actions(&[
                ME.casts(Card::KalonianHydra),
                ME.tapped(Card::Forest, 5),
                Resolve,
                ME.counters(Card::KalonianHydra, CounterKind::PlusOne, 8),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::KalonianHydra),
                ME.counters(Card::KalonianHydra, CounterKind::PlusOne, 24),
            ]),
        // CR 701.10e: the additional counters are modified by Hardened Scales.
        Scenario::new("Hardened Scales makes Hydra enter with five and attack with 11 counters")
            .interaction(&[Card::HardenedScales])
            .battlefield(
                P0,
                &[
                    Card::HardenedScales,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .hand(P0, &[Card::KalonianHydra])
            .life(P1, 100)
            .library(P0, &[Card::Forest; 10])
            .library(P1, &[Card::Forest; 10])
            .actions(&[
                ME.casts(Card::KalonianHydra),
                ME.tapped(Card::Forest, 5),
                Resolve,
                ME.counters(Card::KalonianHydra, CounterKind::PlusOne, 5),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::KalonianHydra),
                ME.counters(Card::KalonianHydra, CounterKind::PlusOne, 11),
            ]),
        Scenario::new("attacking doubles +1/+1 counters on creatures you control")
            .permanents(
                P0,
                &[
                    Permanent::new(Card::KalonianHydra).counters(CounterKind::PlusOne, 4),
                    Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 1),
                ],
            )
            .actions(&[
                ME.attacks_with(Card::KalonianHydra),
                ME.done_attacking(),
                Resolve,
                advance_to(1, TurnStep::EndOfCombat),
                ME.counters(Card::KalonianHydra, CounterKind::PlusOne, 8),
                ME.counters(Prop::Vanilla, CounterKind::PlusOne, 2),
                THEM.life(12),
            ]),
    ];
}
