// Generated from the card store by `just card header`: notes go below the end marker.
//! Wastes
//! Basic Land
//!
//! {T}: Add {C}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Wastes
    .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[Scenario::new("Wastes pays a colorless mana symbol")
        .interaction(&[Card::ItThatHeraldsTheEnd])
        .battlefield(P0, &[Card::Island])
        .hand(P0, &[Card::Wastes, Card::ItThatHeraldsTheEnd])
        .actions(&[
            ME.plays(Card::Wastes),
            ME.casts(Card::ItThatHeraldsTheEnd),
            Resolve,
            ME.tapped(Card::Wastes, 1),
            ME.controls(Card::ItThatHeraldsTheEnd, 1),
        ])];
}
