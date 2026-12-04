// Generated from the card store by `just card header`: notes go below the end marker.
//! Crop Rotation {G}
//! Instant
//!
//! As an additional cost to cast this spell, sacrifice a land.
//! Search your library for a land card, put that card onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CropRotation
    .additional_cost(&[CostPart::sacrifice(land())])
    .abilities(&[Ability::spell().effect(&search(you(), land(), Found::OntoBattlefield))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // The only land is tapped for {G} and sacrificed as the additional cost, then the
        // search puts the other land onto the battlefield.
        Scenario::new("sacrificing a land fetches a land onto the battlefield")
            .battlefield(P0, &[Card::Forest])
            .hand(P0, &[Card::CropRotation])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.casts(Card::CropRotation),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                ME.controls(Card::Island, 1),
            ]),
        // With two lands to choose from, the caster picks which one is sacrificed as the cost.
        Scenario::new("the caster picks the land to sacrifice")
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .hand(P0, &[Card::CropRotation])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.casts(Card::CropRotation),
                ME.picks(Card::Forest),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                ME.controls(Card::Forest, 1),
                ME.controls(Card::Island, 1),
            ]),
        // The sacrifice is a cost, paid as the spell is cast, so a countered Crop Rotation
        // has still cost its land and fetches nothing.
        Scenario::new("a countered Crop Rotation has still sacrificed its land")
            .battlefield(P0, &[Card::Forest])
            .hand(P0, &[Card::CropRotation])
            .library(P0, &[Card::Island])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Card::Counterspell])
            .actions(&[
                ME.casts(Card::CropRotation),
                THEM.casts(Card::Counterspell),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                ME.has(Zone::Graveyard, Card::CropRotation, 1),
                ME.controls(Card::Island, 0),
            ]),
    ];
}
