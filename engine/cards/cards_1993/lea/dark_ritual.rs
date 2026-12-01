// Generated from the card store by `just card header`: notes go below the end marker.
//! Dark Ritual {B}
//! Instant
//!
//! Add {B}{B}{B}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DarkRitual
    .abilities(&[Ability::spell().effect(&add_mana_of_kind(
        you(),
        ManaColor::Black,
        Amount::Fixed(3),
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Mana Tithe counters an unpaid Dark Ritual")
            .interaction(&[Card::ManaTithe])
            .battlefield(P0, &[Card::Swamp])
            .battlefield(P1, &[Card::Plains])
            .hand(P0, &[Card::DarkRitual])
            .hand(P1, &[Card::ManaTithe])
            .actions(&[
                ME.casts(Card::DarkRitual),
                THEM.casts(Card::ManaTithe),
                ME.has(Zone::Graveyard, Card::DarkRitual, 1),
                ME.mana(ManaColor::Black, 0),
            ]),
        Scenario::new("Dark Ritual pays for a spell from the mana pool")
            .battlefield(P0, &[Card::Swamp])
            .hand(P0, &[Card::DarkRitual, Prop::FlashCreature])
            .actions(&[
                ME.casts(Card::DarkRitual),
                Resolve,
                ME.mana(ManaColor::Black, 3),
                ME.casts(Prop::FlashCreature),
                Resolve,
                ME.controls(Prop::FlashCreature, 1),
                ME.mana(ManaColor::Black, 0),
            ]),
    ];
}
