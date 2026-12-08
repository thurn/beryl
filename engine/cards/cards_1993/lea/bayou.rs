// Generated from the card store by `just card header`: notes go below the end marker.
//! Bayou
//! Land — Swamp Forest
//!
//! ({T}: Add {B} or {G}.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Bayou
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Black)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Green)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LAND: &str = Card::Bayou;

    pub const SCENARIOS: &[Scenario] = &[Scenario::new("Bayou pays for black and green spells")
        .battlefield(P0, &[LAND, Card::Mountain, Card::Mountain, Card::Mountain])
        .hand(P0, &[LAND, Prop::FlashCreature, Prop::GreenCreature])
        .actions(&[
            ME.has_subtype(LAND, Subtype::Swamp, true),
            ME.has_subtype(LAND, Subtype::Forest, true),
            ME.casts(Prop::FlashCreature),
            Resolve,
            ME.controls(Prop::FlashCreature, 1),
            ME.plays(LAND),
            ME.casts(Prop::GreenCreature),
            Resolve,
            ME.controls(Prop::GreenCreature, 1),
            ME.tapped(LAND, 2),
        ])];
}
