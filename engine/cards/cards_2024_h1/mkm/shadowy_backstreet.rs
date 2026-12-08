// Generated from the card store by `just card header`: notes go below the end marker.
//! Shadowy Backstreet
//! Land — Plains Swamp
//!
//! ({T}: Add {W} or {B}.)
//! This land enters tapped.
//! When this land enters, surveil 1. (Look at the top card of your library. You may put it into
//! your graveyard.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ShadowyBackstreet
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Black)),
        Ability::replacing(&Replacement::ENTERS_TAPPED),
        when_enters(&surveil(you(), 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Shadowy Backstreet surveils the top card into the graveyard")
            .hand(P0, &[Card::ShadowyBackstreet])
            .library(P0, &[Card::Plains, Card::Swamp])
            .actions(&[
                ME.plays(Card::ShadowyBackstreet),
                ME.tapped(Card::ShadowyBackstreet, 1),
                Resolve,
                ME.picks_up_to(Card::Plains),
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.library_top(&[Card::Swamp]),
            ]),
        Scenario::new("Shadowy Backstreet keeps the surveilled card on top")
            .hand(P0, &[Card::ShadowyBackstreet])
            .library(P0, &[Card::Plains, Card::Swamp])
            .actions(&[
                ME.plays(Card::ShadowyBackstreet),
                Resolve,
                ME.done_picking(),
                ME.has(Zone::Graveyard, Card::Plains, 0),
                ME.library_top(&[Card::Plains, Card::Swamp]),
            ]),
    ];
}
