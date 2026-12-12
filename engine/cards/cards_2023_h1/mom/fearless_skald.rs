// Generated from the card store by `just card header`: notes go below the end marker.
//! Fearless Skald {4}{R}
//! Creature — Dwarf Berserker, 3/2
//!
//! Backup 1 (When this creature enters, put a +1/+1 counter on target creature. If that's another
//! creature, it gains the following ability until end of turn.)
//! Double strike
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FearlessSkald
    .keywords(Keywords::DOUBLE_STRIKE)
    .abilities(&[backup!(
        1,
        &[Modification::AddKeywords(Keywords::DOUBLE_STRIKE)]
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CARD: &str = Card::FearlessSkald;
    const LAND: &str = Card::Mountain;
    /// A 2/1 with no abilities to receive the backup.
    const ELK: &str = Prop::Vanilla;

    pub const SCENARIOS: &[Scenario] = &[
        // The counter stays after the turn ends; the granted ability does not.
        Scenario::new(
            "Fearless Skald's backup gives double strike until end of turn and the counter stays",
        )
        .hand(P0, &[CARD])
        .battlefield(P0, &[ELK, LAND, LAND, LAND, LAND, LAND])
        .actions(&[
            ME.casts(CARD),
            Resolve,
            ME.targets(ELK),
            Resolve,
            ME.counters(ELK, CounterKind::PlusOne, 1),
            ME.pt(ELK, 3, 2),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(ELK),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.life(14),
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(ELK),
            ME.done_attacking(),
            advance_to(3, TurnStep::EndOfCombat),
            THEM.life(11),
            ME.counters(ELK, CounterKind::PlusOne, 1),
        ]),
    ];
}
