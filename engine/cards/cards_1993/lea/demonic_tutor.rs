// Generated from the card store by `just card header`: notes go below the end marker.
//! Demonic Tutor {1}{B}
//! Sorcery
//!
//! Search your library for a card, put that card into your hand, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DemonicTutor
    .abilities(&[Ability::spell().effect(&search(you(), Filter::Any, Found::ToHand))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TUTOR: &str = Card::DemonicTutor;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Demonic Tutor must find a card from a non-empty library")
            .hand(P0, &[TUTOR])
            .battlefield(P0, &[Card::Swamp; 2])
            .library(P0, &[Card::Island, Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.casts(TUTOR),
                Resolve,
                // Only the two library cards are offered; finding nothing is not an option.
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Card::Island),
                ME.has(Zone::Hand, Card::Island, 1),
                ME.has_cards(Zone::Library, 1),
                ME.has(Zone::Graveyard, TUTOR, 1),
            ]),
        // The search offers a library holding every card type the stand-ins cover.
        // A report said recording this moment panicked the session with "derived
        // characteristics of a permanent"; it records cleanly, and stays to guard
        // any session code that reads a permanent's characteristics from a library card.
        Scenario::new("Demonic Tutor searches a library of every card type")
            .hand(P0, &[TUTOR])
            .battlefield(P0, &[Card::Swamp; 2])
            .library(
                P0,
                &[
                    Prop::Instant,
                    Prop::Flier,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                    Prop::GreenWhiteCreature,
                    Prop::ColorlessCreature,
                    Prop::FlashCreature,
                    Prop::Artifact,
                    Prop::Removal,
                    Prop::Sorcery,
                    Prop::UntargetedSpell,
                    Prop::Planeswalker,
                    Prop::Equipment,
                    Prop::NonbasicLand,
                    Prop::Regeneration,
                    Prop::Thief,
                    Prop::Shielded,
                ],
            )
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.casts(TUTOR),
                Resolve,
                ME.deciding(DecisionKind::ChooseObject, 17),
                ME.picks(Prop::Instant),
                ME.has(Zone::Hand, Prop::Instant, 1),
                ME.has_cards(Zone::Library, 16),
            ]),
        Scenario::new("Demonic Tutor finds nothing from an empty library")
            .hand(P0, &[TUTOR])
            .battlefield(P0, &[Card::Swamp; 2])
            .library(P0, &[])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.casts(TUTOR),
                Resolve,
                ME.has_cards(Zone::Hand, 0),
                ME.has_cards(Zone::Library, 0),
                ME.has(Zone::Graveyard, TUTOR, 1),
            ]),
    ];
}
