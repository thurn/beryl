// Generated from the card store by `just card header`: notes go below the end marker.
//! Scrubland
//! Land — Plains Swamp
//!
//! ({T}: Add {W} or {B}.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Scrubland
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Black)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Scrubland pays for white and black spells")
            .interaction(&[Card::DarkRitual])
            .battlefield(P0, &[Card::Scrubland, Card::Scrubland])
            .hand(P0, &[Prop::Artifact, Card::DarkRitual])
            .actions(&[
                ME.casts(Prop::Artifact),
                Resolve,
                ME.controls(Prop::Artifact, 1),
                ME.casts(Card::DarkRitual),
                Resolve,
                ME.mana(ManaColor::Black, 3),
                ME.tapped(Card::Scrubland, 2),
            ]),
        Scenario::new("Wasteland can destroy Scrubland")
            .interaction(&[Card::Wasteland])
            .battlefield(P0, &[Card::Wasteland])
            .battlefield(P1, &[Card::Scrubland, Card::Plains, Card::Swamp])
            .actions(&[
                THEM.has_subtype(Card::Scrubland, Subtype::Plains, true),
                THEM.has_subtype(Card::Scrubland, Subtype::Swamp, true),
                ME.activates(Card::Wasteland, 1),
                ME.targets(Card::Scrubland),
                Resolve,
                THEM.has(Zone::Graveyard, Card::Scrubland, 1),
                THEM.controls(Card::Plains, 1),
                THEM.controls(Card::Swamp, 1),
            ]),
    ];
}
