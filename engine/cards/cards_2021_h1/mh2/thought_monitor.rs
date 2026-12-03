// Generated from the card store by `just card header`: notes go below the end marker.
//! Thought Monitor {6}{U}
//! Artifact Creature — Construct, 2/2
//!
//! Affinity for artifacts (This spell costs {1} less to cast for each artifact you control.)
//! Flying
//! When this creature enters, draw two cards.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ThoughtMonitor
    .keywords(Keywords::FLYING)
    .abilities(&[
        Ability::affinity(&AFFINITY_FOR_ARTIFACTS),
        when_enters(&draw(you(), 2)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MONITOR: &str = Card::ThoughtMonitor;

    pub const SCENARIOS: &[Scenario] = &[
        // The cost falls as an artifact enters while Thought Monitor waits in hand: {4}{U}
        // beside two artifacts, then {3}{U} once Mox Opal joins them, which its owner's hand
        // shows.
        Scenario::new("Thought Monitor in hand costs less as an artifact enters")
            .interaction(&[Card::MoxOpal])
            .battlefield(P0, &[Card::Island, Prop::Artifact, Prop::Artifact])
            .hand(P0, &[MONITOR, Card::MoxOpal])
            .actions(&[
                ME.casts(Card::MoxOpal),
                Resolve,
                ME.controls(Card::MoxOpal, 1),
                ME.has_cards(Zone::Hand, 1),
            ]),
        Scenario::new("Thought Monitor costs one less for each artifact its controller controls")
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::Artifact,
                    Prop::Artifact,
                ],
            )
            .battlefield(P1, &[Prop::Artifact])
            .hand(P0, &[MONITOR])
            .library(P0, &[Card::Island; 3])
            .actions(&[
                ME.casts(MONITOR),
                ME.tapped(Card::Island, 5),
                Resolve,
                Resolve,
                ME.controls(MONITOR, 1),
                ME.has_cards(Zone::Hand, 2),
            ]),
        // Trinisphere itself is one of the five artifacts, so affinity would make the spell
        // cost {1}{U}, and Trinisphere raises the total to three.
        Scenario::new("Thought Monitor with four artifacts under Trinisphere costs three")
            .interaction(&[Card::Trinisphere])
            .battlefield(
                P0,
                &[
                    Card::Trinisphere,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::Artifact,
                    Prop::Artifact,
                    Prop::Artifact,
                    Prop::Artifact,
                ],
            )
            .hand(P0, &[MONITOR])
            .library(P0, &[Card::Island; 3])
            .actions(&[
                ME.casts(MONITOR),
                ME.tapped(Card::Island, 3),
                Resolve,
                Resolve,
                ME.controls(MONITOR, 1),
            ]),
    ];
}
