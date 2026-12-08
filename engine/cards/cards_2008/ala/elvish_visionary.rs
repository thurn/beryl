// Generated from the card store by `just card header`: notes go below the end marker.
//! Elvish Visionary {1}{G}
//! Creature — Elf Shaman, 1/1
//!
//! When this creature enters, draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ElvishVisionary
    .abilities(&[when_enters(&draw(you(), 1))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Elvish Visionary draws one card when its enters trigger resolves")
                .battlefield(P0, &[Card::Forest; 2])
                .hand(P0, &[Card::ElvishVisionary])
                .library(P0, &[Card::Island, Card::Plains])
                .actions(&[
                    ME.casts(Card::ElvishVisionary),
                    Resolve,
                    ME.controls(Card::ElvishVisionary, 1),
                    ME.has_cards(Zone::Hand, 0),
                    Resolve,
                    ME.has(Zone::Hand, Card::Island, 1),
                    ME.has_cards(Zone::Hand, 1),
                    THEM.has_cards(Zone::Hand, 0),
                ]),
        ];
}
