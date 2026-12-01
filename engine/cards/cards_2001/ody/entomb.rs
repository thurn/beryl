// Generated from the card store by `just card header`: notes go below the end marker.
//! Entomb {B}
//! Instant
//!
//! Search your library for a card, put that card into your graveyard, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Entomb
    .abilities(&[Ability::spell().effect(&search(you(), Filter::Any, Found::IntoGraveyard))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Entomb finds a card to escape with Underworld Breach")
            .interaction(&[Card::UnderworldBreach])
            .hand(P0, &[Card::Entomb])
            .battlefield(
                P0,
                &[
                    Card::UnderworldBreach,
                    Card::Swamp,
                    Card::Island,
                    Card::Island,
                ],
            )
            .graveyard(P0, &[Card::Island, Card::Island])
            .library(
                P0,
                &[
                    Prop::Vanilla,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.casts(Card::Entomb),
                Resolve,
                ME.picks(Prop::Vanilla),
                ME.escapes(Prop::Vanilla),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Entomb puts a chosen card into the graveyard")
            .hand(P0, &[Card::Entomb])
            .battlefield(P0, &[Card::Swamp])
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.casts(Card::Entomb),
                Resolve,
                ME.picks(Card::Island),
                ME.has(Zone::Graveyard, Card::Island, 1),
                ME.has_cards(Zone::Library, 1),
            ]),
    ];
}
