// Generated from the card store by `just card header`: notes go below the end marker.
//! Narset, Parter of Veils {1}{U}{U}
//! Legendary Planeswalker — Narset, loyalty 5
//!
//! Each opponent can't draw more than one card each turn.
//! −2: Look at the top four cards of your library. You may reveal a noncreature, nonland card from
//! among them and put it into your hand. Put the rest on the bottom of your library in a random
//! order.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::NarsetParterOfVeils
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::EachOpponent,
            what: Governed::Player(PlayerRules::ONE_DRAW_EACH_TURN),
            when: When::AsUsual,
        }),
        Ability::loyalty(-2).effect(&dig(
            you(),
            4,
            Taken::MayReveal(Filter::Not(&Filter::Types(
                Types::CREATURE.union(Types::LAND),
            ))),
            LibraryOrder::Random,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const NARSET: &str = Card::NarsetParterOfVeils;

    pub const SCENARIOS: &[Scenario] = &[
        // Oust and the instant qualify among the top four; the artifact, fifth, is not looked at.
        Scenario::new("Narset's minus two takes a noncreature, nonland card")
            .battlefield(P0, &[NARSET])
            .library(
                P0,
                &[
                    Card::Plains,
                    Prop::Instant,
                    Prop::Flier,
                    Card::Oust,
                    Prop::Artifact,
                ],
            )
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(NARSET, 1),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Card::Oust),
                ME.has(Zone::Hand, Card::Oust, 1),
                ME.has_cards(Zone::Library, 4),
                ME.has_loyalty(NARSET, 3),
            ]),
        // Her controller draws three from Concentrate; the opponent's Brainstorm, cast before
        // they have drawn this turn, draws one card and so puts back two of three cards.
        Scenario::new("Narset limits only the opponents' draws")
            .interaction(&[Card::Concentrate, Card::Brainstorm])
            .hand(P0, &[Card::Concentrate])
            .hand(P1, &[Card::Brainstorm, Card::Plains, Card::Plains])
            .battlefield(
                P0,
                &[
                    NARSET,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .battlefield(P1, &[Card::Island])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Plains; 4])
            .actions(&[
                ME.casts(Card::Concentrate),
                Resolve,
                ME.has_cards(Zone::Hand, 3),
                ME.passes(),
                THEM.casts(Card::Brainstorm),
                ME.passes(),
                THEM.has_cards(Zone::Hand, 1),
            ]),
        // The opponent has already drawn for their turn, so Brainstorm draws nothing, and the
        // two cards it puts back come from the hand they had.
        Scenario::new("Narset stops an opponent's Brainstorm after their draw step")
            .interaction(&[Card::Brainstorm])
            .at(2, P1, TurnStep::Upkeep)
            .hand(P1, &[Card::Brainstorm, Card::Plains, Card::Swamp])
            .battlefield(P0, &[NARSET])
            .battlefield(P1, &[Card::Island])
            .library(P0, &[Card::Plains; 4])
            .library(
                P1,
                &[Card::Forest, Card::Plains, Card::Mountain, Card::Island],
            )
            .actions(&[
                THEM.passes(),
                THEM.has(Zone::Hand, Card::Forest, 1),
                THEM.casts(Card::Brainstorm),
                Resolve,
                THEM.picks(Card::Plains),
                THEM.picks(Card::Swamp),
                THEM.has_cards(Zone::Hand, 1),
                THEM.has(Zone::Hand, Card::Forest, 1),
                THEM.has_cards(Zone::Library, 5),
            ]),
        // Hullbreacher replaces each of the opponent's three draws, outside their draw step, with
        // a Treasure for its controller. A replaced draw draws no card, so Narset, whose limit is
        // on cards drawn, never stops the next one: all three are replaced.
        Scenario::new(
            "Narset and Hullbreacher replace all three of an opponent's Brainstorm draws",
        )
        .interaction(&[Card::Hullbreacher, Card::Brainstorm])
        .battlefield(P0, &[NARSET, Card::Hullbreacher])
        .hand(P1, &[Card::Brainstorm, Card::Plains, Card::Swamp])
        .battlefield(P1, &[Card::Island])
        .library(P0, &[Card::Plains; 4])
        .library(
            P1,
            &[Card::Forest, Card::Mountain, Card::Island, Card::Plains],
        )
        .actions(&[
            ME.passes(),
            THEM.casts(Card::Brainstorm),
            THEM.picks(Card::Plains),
            ME.controls(crate::tokens::TREASURE_TOKEN, 3),
            THEM.has_cards(Zone::Hand, 0),
            THEM.has_cards(Zone::Library, 6),
        ]),
        // Narset sees the cards the opponent drew before she entered: the first Brainstorm
        // drew three, so the second, after she is cast, draws none.
        Scenario::new("Narset counts cards an opponent drew before she entered")
            .interaction(&[Card::Brainstorm])
            .hand(P0, &[NARSET])
            .battlefield(P0, &[Card::Island, Card::Island, Card::Island])
            .hand(
                P1,
                &[
                    Card::Brainstorm,
                    Card::Brainstorm,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .battlefield(P1, &[Card::Island, Card::Island])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Plains; 8])
            .actions(&[
                ME.passes(),
                THEM.casts(Card::Brainstorm),
                THEM.passes(),
                THEM.picks(Card::Plains),
                THEM.picks(Card::Plains),
                THEM.has_cards(Zone::Hand, 4),
                ME.casts(NARSET),
                Resolve,
                ME.passes(),
                THEM.casts(Card::Brainstorm),
                THEM.has_cards(Zone::Hand, 1),
            ]),
    ];
}
