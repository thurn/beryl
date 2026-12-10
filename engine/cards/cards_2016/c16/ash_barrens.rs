// Generated from the card store by `just card header`: notes go below the end marker.
//! Ash Barrens
//! Land
//!
//! {T}: Add {C}.
//! Basic landcycling {1} ({1}, Discard this card: Search your library for a basic land card, reveal
//! it, put it into your hand, then shuffle.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::AshBarrens
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::typecycling(
            ManaCost::generic(1),
            &typecycling_search(Filter::All(&[
                Filter::Supertypes(Supertypes::BASIC),
                Filter::Types(Types::LAND),
            ])),
        ),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BARRENS: &str = Card::AshBarrens;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Ash Barrens basic landcycling finds a basic land of any type")
            .hand(P0, &[BARRENS])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Island, Card::Swamp, Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(BARRENS, 1),
                Resolve,
                ME.picks_up_to(Card::Swamp),
                ME.has(Zone::Graveyard, BARRENS, 1),
                ME.has(Zone::Hand, Card::Swamp, 1),
                ME.has_cards(Zone::Library, 2),
            ]),
        Scenario::new("Ash Barrens basic landcycling cannot find a nonbasic land")
            .hand(P0, &[BARRENS])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Prop::NonbasicLand, Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(BARRENS, 1),
                Resolve,
                ME.picks_up_to(Card::Plains),
                ME.has(Zone::Hand, Prop::NonbasicLand, 0),
                ME.has(Zone::Hand, Card::Plains, 1),
            ]),
    ];
}
