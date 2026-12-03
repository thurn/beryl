// Generated from the card store by `just card header`: notes go below the end marker.
//! Thassa's Oracle {U}{U}
//! Creature — Merfolk Wizard, 1/3
//!
//! When this creature enters, look at the top X cards of your library, where X is your devotion to
//! blue. Put up to one of them on top of your library and the rest on the bottom of your library in
//! a random order. If X is greater than or equal to the number of cards in your library, you win
//! the game. (Each {U} in the mana costs of permanents you control counts toward your devotion to
//! blue.)
// End of the generated card header.

use crate::prelude::*;

const DEVOTION: Amount = Amount::Devotion {
    players: Players::You,
    colors: Colors::BLUE,
};

pub static CARD: CardDef = Printed::ThassasOracle
    .abilities(&[when_enters(&sequence(&[
        dig_up_to_top(
            you(),
            DEVOTION,
            Taken::None,
            1,
            LibraryRest::Bottom(LibraryOrder::Random),
        ),
        if_then(
            Condition::Compare(
                DEVOTION,
                Comparison::AtLeast,
                Amount::Count(&library_of(&Players::You)),
            ),
            &win_game(you()),
        ),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // Devotion to blue is 2 with the Oracle on the battlefield and the library has two
        // cards, so 2 is at least 2 and its controller wins.
        Scenario::new("Thassa's Oracle wins when devotion reaches the library size")
            .battlefield(P0, &[Card::Island; 2])
            .hand(P0, &[Card::ThassasOracle])
            .library(P0, &[Card::Tundra, Card::Plains])
            .actions(&[
                ME.casts(Card::ThassasOracle),
                Resolve,
                Resolve,
                ME.yes(),
                ME.picks(Card::Plains),
                wins(ME),
            ]),
        // Two cards looked at in a library of five: no win. Plains goes back on top and Tundra
        // to the bottom.
        Scenario::new("Thassa's Oracle looks at two cards and puts one back on top")
            .battlefield(P0, &[Card::Island; 2])
            .hand(P0, &[Card::ThassasOracle])
            .library(
                P0,
                &[
                    Card::Tundra,
                    Card::Plains,
                    Card::Island,
                    Card::Counterspell,
                    Prop::Artifact,
                ],
            )
            .actions(&[
                ME.casts(Card::ThassasOracle),
                Resolve,
                Resolve,
                ME.yes(),
                ME.picks(Card::Plains),
                ME.library_top(&[
                    Card::Plains,
                    Card::Island,
                    Card::Counterspell,
                    Prop::Artifact,
                    Card::Tundra,
                ]),
            ]),
        // Stifle counters the enters trigger, so the Oracle never looks at the library and the
        // comparison of devotion with the library's size is never made: nobody wins.
        Scenario::new("Thassa's Oracle with its trigger stifled wins nothing")
            .interaction(&[Card::Stifle])
            .battlefield(P0, &[Card::Island; 2])
            .hand(P0, &[Card::ThassasOracle])
            .library(P0, &[Card::Tundra, Card::Plains])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Stifle])
            .actions(&[
                ME.casts(Card::ThassasOracle),
                Resolve,
                ME.passes(),
                THEM.casts(Card::Stifle),
                stack(0),
                ME.controls(Card::ThassasOracle, 1),
                ME.has_cards(Zone::Library, 2),
                ME.life(20),
                THEM.life(20),
                THEM.has(Zone::Graveyard, Card::Stifle, 1),
                advance_to(2, TurnStep::Draw),
                ME.has_cards(Zone::Library, 2),
            ]),
        // Get Lost destroys the Oracle in response to its trigger, so devotion to blue is zero as
        // the trigger resolves: nothing is looked at or moved, and 0 is less than the two cards of
        // the library, so nobody wins.
        Scenario::new(
            "Thassa's Oracle whose devotion is zero as its trigger resolves looks at nothing",
        )
        .interaction(&[Card::GetLost])
        .battlefield(P0, &[Card::Island; 2])
        .hand(P0, &[Card::ThassasOracle])
        .library(P0, &[Card::Tundra, Card::Plains])
        .battlefield(P1, &[Card::Plains, Card::Plains])
        .hand(P1, &[Card::GetLost])
        .actions(&[
            ME.casts(Card::ThassasOracle),
            Resolve,
            ME.passes(),
            THEM.casts(Card::GetLost),
            Resolve,
            ME.controls(Card::ThassasOracle, 0),
            ME.library_top(&[Card::Tundra, Card::Plains]),
            ME.life(20),
        ]),
    ];
}
