// Generated from the card store by `just card header`: notes go below the end marker.
//! Ponder {U}
//! Sorcery
//!
//! Look at the top three cards of your library, then put them back in any order. You may shuffle.
//! Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Ponder
    .abilities(&[Ability::spell().effect(&sequence(&[
        reorder_top(you(), 3),
        may(you(), &shuffle(you())),
        draw(you(), 1),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Notion Thief replaces Ponder's draw")
            .interaction(&[Card::NotionThief])
            .hand(P0, &[Card::Ponder])
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[Card::NotionThief])
            .library(P0, &[Card::Plains, Card::Swamp, Card::Forest])
            .library(P1, &[Card::Mountain, Card::Island])
            .actions(&[
                ME.casts(Card::Ponder),
                Resolve,
                ME.picks(Card::Forest),
                ME.picks(Card::Swamp),
                ME.no(),
                ME.has_cards(Zone::Hand, 0),
                THEM.has(Zone::Hand, Card::Mountain, 1),
                ME.has_cards(Zone::Library, 3),
            ]),
        Scenario::new("Ponder keeps the reordered library")
            .hand(P0, &[Card::Ponder])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Plains, Card::Swamp, Card::Forest])
            .actions(&[
                ME.casts(Card::Ponder),
                Resolve,
                ME.picks(Card::Forest),
                ME.picks(Card::Swamp),
                ME.no(),
                ME.has_cards(Zone::Hand, 1),
                ME.has_cards(Zone::Library, 2),
            ]),
        Scenario::new("Ponder shuffles after reordering")
            .hand(P0, &[Card::Ponder])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Plains, Card::Swamp, Card::Forest])
            .library(
                P1,
                &[Card::Island, Card::Mountain, Card::Forest, Card::Swamp],
            )
            .actions(&[
                ME.casts(Card::Ponder),
                Resolve,
                ME.picks(Card::Forest),
                ME.picks(Card::Swamp),
                ME.yes(),
                ME.has_cards(Zone::Hand, 1),
                ME.has_cards(Zone::Library, 2),
                THEM.library_top(&[Card::Island, Card::Mountain, Card::Forest, Card::Swamp]),
            ]),
    ];
}
