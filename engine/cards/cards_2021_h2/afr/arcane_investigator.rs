// Generated from the card store by `just card header`: notes go below the end marker.
//! Arcane Investigator {1}{U}
//! Creature — Elf Wizard, 2/1
//!
//! Search the Room — {5}{U}: Roll a d20.
//! 1—9 | Draw a card.
//! 10—20 | Look at the top three cards of your library. Put one of them into your hand and the rest
//! on the bottom of your library in any order.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ArcaneInvestigator
    .abilities(&[
        Ability::activated(Cost::mana(mana("{5}{U}"))).effect(&Effect::roll_d(
            20,
            &[
                row(1, 9, &[draw(you(), 1)]),
                row(10, 20, &[dig(you(), 3, Taken::Put(1), LibraryOrder::Any)]),
            ],
        )),
    ])
    .flavor_words(&[FlavorWord::new(0, "Search the Room")])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    /// Arcane Investigator and twelve Islands, enough for two activations.
    const BOARD: &[&str] = &[
        Card::ArcaneInvestigator,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
        Card::Island,
    ];

    pub const SCENARIOS: &[Scenario] = &[
        // A 9 draws a card; a 10, in the same turn, looks at three and takes one.
        Scenario::new("Arcane Investigator draws on a 9 and looks at three on a 10")
            .rolls(&[9, 10])
            .battlefield(P0, BOARD)
            .library(
                P0,
                &[
                    Card::Plains,
                    Card::Swamp,
                    Card::Mountain,
                    Card::Forest,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.activates(Card::ArcaneInvestigator, 0),
                Resolve,
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has_cards(Zone::Library, 4),
                ME.activates(Card::ArcaneInvestigator, 0),
                Resolve,
                ME.picks(Card::Forest),
                // The other two go to the bottom in an order of the player's choosing.
                ME.picks(Card::Swamp),
                ME.has(Zone::Hand, Card::Forest, 1),
                ME.has_cards(Zone::Hand, 2),
                ME.has_cards(Zone::Library, 3),
            ]),
        // With two cards in the library, a 20 looks at both and takes one.
        Scenario::new("Arcane Investigator rolling 20 with two cards left takes one of them")
            .rolls(&[20])
            .battlefield(P0, BOARD)
            .library(P0, &[Card::Plains, Card::Swamp])
            .actions(&[
                ME.activates(Card::ArcaneInvestigator, 0),
                Resolve,
                ME.picks(Card::Swamp),
                ME.has(Zone::Hand, Card::Swamp, 1),
                ME.has(Zone::Library, Card::Plains, 1),
                ME.has_cards(Zone::Hand, 1),
            ]),
    ];
}
