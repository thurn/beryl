// Generated from the card store by `just card header`: notes go below the end marker.
//! Generous Ent {5}{G}
//! Creature — Treefolk, 5/7
//!
//! Reach
//! When this creature enters, create a Food token. (It's an artifact with "{2}, {T}, Sacrifice this
//! token: You gain 3 life.")
//! Forestcycling {1} ({1}, Discard this card: Search your library for a Forest card, reveal it, put
//! it into your hand, then shuffle.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GenerousEnt
    .keywords(Keywords::REACH)
    .abilities(&[
        when_enters(&create_tokens(you(), &crate::tokens::FOOD, 1)),
        Ability::typecycling(
            ManaCost::generic(1),
            &typecycling_search(Filter::Subtype(Subtype::Forest)),
        ),
    ])
    .card()
    .creating(&[&crate::tokens::FOOD]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ENT: &str = Card::GenerousEnt;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Generous Ent forestcycling finds a Forest")
            .hand(P0, &[ENT])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Island, Card::Forest, Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(ENT, 1),
                Resolve,
                ME.picks_up_to(Card::Forest),
                ME.has(Zone::Graveyard, ENT, 1),
                ME.has(Zone::Hand, Card::Forest, 1),
                ME.has_cards(Zone::Library, 2),
            ]),
        Scenario::new("Generous Ent forestcycling finds nothing when it declines")
            .hand(P0, &[ENT])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Island, Card::Forest, Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(ENT, 1),
                Resolve,
                ME.done_picking(),
                ME.has(Zone::Graveyard, ENT, 1),
                ME.has(Zone::Hand, Card::Forest, 0),
                ME.has_cards(Zone::Library, 3),
            ]),
        Scenario::new("Generous Ent forestcycling with no Forest in the library")
            .hand(P0, &[ENT])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Island, Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(ENT, 1),
                Resolve,
                ME.has(Zone::Graveyard, ENT, 1),
                ME.has_cards(Zone::Hand, 0),
                ME.has_cards(Zone::Library, 2),
            ]),
        Scenario::new("A tapped Food cannot be sacrificed for life")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[Card::Forest])
            .battlefield(P0, &[ENT, Card::Forest, Card::Forest])
            .permanents(
                P0,
                &[Permanent::token(crate::tokens::FOOD_TOKEN).tapped()],
            )
            .library(P0, &[Card::Island])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.can_activate(crate::tokens::FOOD_TOKEN, false),
                ME.life(20),
            ]),
        Scenario::new("Generous Ent makes a Food that gains 3 life")
            .hand(P0, &[ENT])
            .battlefield(P0, &[Card::Forest; 8])
            .library(P0, &[Card::Island])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.casts(ENT),
                Resolve,
                Resolve,
                ME.controls(crate::tokens::FOOD_TOKEN, 1),
                ME.activates(crate::tokens::FOOD_TOKEN, 0),
                Resolve,
                ME.life(23),
                ME.controls(crate::tokens::FOOD_TOKEN, 0),
            ]),
    ];
}
