// Generated from the card store by `just card header`: notes go below the end marker.
//! Quantum Riddler {3}{U}{U}
//! Creature — Sphinx, 4/6
//!
//! Flying
//! When this creature enters, draw a card.
//! As long as you have one or fewer cards in hand, if you would draw one or more cards, you draw
//! that many cards plus one instead.
//! Warp {1}{U}
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::QuantumRiddler
    .keywords(Keywords::FLYING)
    .abilities(&[
        when_enters(&draw(you(), 1)),
        Ability::replacing(&Replacement::draws_plus(Players::You, 1)).only_if(&Condition::Compare(
            Amount::Count(&hand_of(&Players::You)),
            Comparison::AtMost,
            Amount::Fixed(1),
        )),
    ])
    .casting(&[CastingOption::Warp(mana("{1}{U}"))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("A flickered warped Quantum Riddler stays on the battlefield")
            .interaction(&[Card::Flickerwisp])
            .hand(P0, &[Card::QuantumRiddler, Card::Flickerwisp])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .library(P0, &[Card::Island; 8])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::QuantumRiddler,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                Resolve,
                ME.casts(Card::Flickerwisp),
                Resolve,
                ME.targets(Card::QuantumRiddler),
                Resolve,
                ME.has(Zone::Exile, Card::QuantumRiddler, 1),
                advance_to(1, TurnStep::PostcombatMain),
                ME.passes(),
                ME.chooses(DecisionKind::TriggerOrder, Card::QuantumRiddler),
                Resolve,
                Resolve,
                ME.controls(Card::QuantumRiddler, 1),
                ME.has(Zone::Exile, Card::QuantumRiddler, 0),
            ]),
        Scenario::new("Quantum Riddler increases a draw before Notion Thief replaces each card")
            .interaction(&[Card::Concentrate, Card::NotionThief])
            .battlefield(
                P0,
                &[
                    Card::QuantumRiddler,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .battlefield(P1, &[Card::NotionThief])
            .hand(P0, &[Card::Concentrate])
            .library(P0, &[Card::Island; 5])
            .library(P1, &[Card::Plains; 5])
            .actions(&[
                ME.casts(Card::Concentrate),
                Resolve,
                ME.has_cards(Zone::Hand, 0),
                THEM.has_cards(Zone::Hand, 4),
            ]),
        Scenario::new("Warp Quantum Riddler and cast it from exile")
            .hand(P0, &[Card::QuantumRiddler])
            .battlefield(P0, &[Card::Island; 5])
            .library(P0, &[Card::Island; 8])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::QuantumRiddler,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                Resolve,
                ME.has_cards(Zone::Hand, 2),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.has(Zone::Exile, Card::QuantumRiddler, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(Card::QuantumRiddler),
                Resolve,
                Resolve,
                ME.controls(Card::QuantumRiddler, 1),
            ]),
    ];
}
