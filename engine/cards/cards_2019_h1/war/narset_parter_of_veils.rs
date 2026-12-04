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
        // The opponent's draw step already drew their one card, so Brainstorm draws nothing and
        // they still put two cards back.
        Scenario::new("Narset: Brainstorm after the turn's draw draws nothing")
            .interaction(&[Card::Brainstorm])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[NARSET])
            .hand(P1, &[Card::Brainstorm, Card::Plains, Card::Plains])
            .battlefield(P1, &[Card::Island])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Island, Card::Swamp, Card::Forest, Card::Mountain])
            .actions(&[
                THEM.casts(Card::Brainstorm),
                Resolve,
                THEM.picks(Card::Plains),
                THEM.picks(Card::Plains),
                THEM.has_cards(Zone::Hand, 1),
                THEM.library_top(&[Card::Plains, Card::Plains, Card::Swamp]),
            ]),
        // A draw Narset disallows is no draw at all, so Hullbreacher has nothing to replace: the
        // opponent, who drew in their draw step, gets no Treasure for their Brainstorm.
        Scenario::new("Narset stops a draw before Hullbreacher can replace it")
            .interaction(&[Card::Hullbreacher, Card::Brainstorm])
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P1, &[Card::Brainstorm, Card::Plains, Card::Plains])
            .battlefield(P0, &[NARSET, Card::Hullbreacher])
            .battlefield(P1, &[Card::Island])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Island, Card::Swamp, Card::Forest, Card::Mountain])
            .actions(&[
                THEM.casts(Card::Brainstorm),
                Resolve,
                THEM.picks(Card::Plains),
                THEM.picks(Card::Plains),
                ME.controls(crate::tokens::TREASURE_TOKEN, 0),
                THEM.has_cards(Zone::Hand, 1),
            ]),
        // The opponent has drawn nothing yet, so Hullbreacher replaces all three draws of their
        // Brainstorm. A replaced draw draws no card, so it never uses up Narset's one draw.
        Scenario::new("Narset and Hullbreacher replace all three draws of Brainstorm")
            .interaction(&[Card::Hullbreacher, Card::Brainstorm])
            .hand(P1, &[Card::Brainstorm, Card::Plains, Card::Plains])
            .battlefield(P0, &[NARSET, Card::Hullbreacher])
            .battlefield(P1, &[Card::Island])
            .library(P0, &[Card::Plains; 4])
            .library(P1, &[Card::Plains; 4])
            .actions(&[
                ME.passes(),
                THEM.casts(Card::Brainstorm),
                ME.passes(),
                // Their hand is the two Plains, which both go back with no choice to make.
                ME.controls(crate::tokens::TREASURE_TOKEN, 3),
                THEM.has_cards(Zone::Hand, 0),
                THEM.has_cards(Zone::Library, 6),
            ]),
    ];
}
