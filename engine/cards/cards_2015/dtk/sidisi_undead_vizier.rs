// Generated from the card store by `just card header`: notes go below the end marker.
//! Sidisi, Undead Vizier {3}{B}{B}
//! Legendary Creature — Zombie Snake, 4/6
//!
//! Deathtouch
//! Exploit (When this creature enters, you may sacrifice a creature.)
//! When Sidisi exploits a creature, you may search your library for a card, put it into your hand,
//! then shuffle.
// End of the generated card header.

use crate::prelude::*;
use vellum_card::Subject;

/// "When Sidisi exploits a creature": it triggers even when Sidisi sacrificed itself.
const EXPLOITS: Trigger = Trigger::of(TriggerEvent::Exploits, Subject::This);

pub static CARD: CardDef = Printed::SidisiUndeadVizier
    .keywords(Keywords::DEATHTOUCH)
    .abilities(&[
        Ability::exploit(),
        Ability::triggered(&EXPLOITS)
            .effect(&may(you(), &search(you(), Filter::Any, Found::ToHand))),
    ])
    .card();
#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SIDISI: &str = Card::SidisiUndeadVizier;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Sidisi exploiting another creature tutors a card to hand")
            .hand(P0, &[SIDISI])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Prop::Vanilla,
                ],
            )
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.casts(SIDISI),
                Resolve,
                Resolve,
                ME.picks_up_to(Prop::Vanilla),
                ME.controls(Prop::Vanilla, 0),
                Resolve,
                ME.yes(),
                ME.picks(Card::Island),
                ME.has(Zone::Hand, Card::Island, 1),
                ME.has_cards(Zone::Library, 1),
            ]),
        // The ruling: a creature that exploits itself still triggers its own "when it
        // exploits a creature" ability.
        Scenario::new("Sidisi exploiting itself still tutors a card to hand")
            .hand(P0, &[SIDISI])
            .battlefield(P0, &[Card::Swamp; 5])
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.casts(SIDISI),
                Resolve,
                Resolve,
                ME.picks_up_to(SIDISI),
                ME.controls(SIDISI, 0),
                Resolve,
                ME.yes(),
                ME.picks(Card::Island),
                ME.has(Zone::Hand, Card::Island, 1),
            ]),
        // The ruling: with Sidisi gone as exploit resolves, sacrificing a creature gives nothing.
        Scenario::new("Sidisi bounced in response to exploit does not tutor")
            .hand(P0, &[SIDISI])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Prop::Vanilla,
                    Prop::GreenCreature,
                ],
            )
            .hand(P1, &[Prop::Removal])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.casts(SIDISI),
                Resolve,
                stack(1),
                ME.passes(),
                THEM.casts(Prop::Removal),
                THEM.targets(SIDISI),
                Resolve,
                Resolve,
                ME.picks_up_to(Prop::Vanilla),
                ME.controls(Prop::Vanilla, 0),
                ME.controls(Prop::GreenCreature, 1),
                stack(0),
                ME.has(Zone::Hand, SIDISI, 1),
                ME.has_cards(Zone::Library, 2),
            ]),
        Scenario::new("Sidisi declining to exploit searches for nothing")
            .hand(P0, &[SIDISI])
            .battlefield(
                P0,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Prop::Vanilla,
                ],
            )
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.casts(SIDISI),
                Resolve,
                Resolve,
                ME.done_picking(),
                ME.controls(Prop::Vanilla, 1),
                ME.controls(SIDISI, 1),
                ME.has_cards(Zone::Library, 2),
            ]),
    ];
}
