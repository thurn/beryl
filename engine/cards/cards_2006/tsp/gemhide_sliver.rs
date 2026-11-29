// Generated from the card store by `just card header`: notes go below the end marker.
//! Gemhide Sliver {1}{G}
//! Creature — Sliver, 1/1
//!
//! All Slivers have "{T}: Add one mana of any color."
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GemhideSliver
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter: Filter::Subtype(Subtype::Sliver),
        },
        condition: None,
        modifications: &[Modification::grant(0)],
    })])
    .grants(&[Ability::tap_for_mana(ManaSet::any_color(1))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 613.1f adds the granted abilities; CR 603.2 triggers the enters ability granted
        // by Harmonic Sliver.
        Scenario::new("Five different Slivers grant their abilities to each other")
            .interaction(&[
                Card::NecroticSliver,
                Card::HarmonicSliver,
                Card::HibernationSliver,
                Card::AcidicSliver,
                Card::MetallicSliver,
            ])
            .battlefield(
                P0,
                &[
                    Card::GemhideSliver,
                    Card::NecroticSliver,
                    Card::HarmonicSliver,
                    Card::HibernationSliver,
                    Card::AcidicSliver,
                ],
            )
            .battlefield(P1, &[Prop::Artifact])
            .hand(P0, &[Card::MetallicSliver])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 17),
                ME.casts(Card::MetallicSliver),
                Resolve,
                ME.controls(Card::MetallicSliver, 1),
                ME.targets(Prop::Artifact),
                stack(1),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
                ME.controls(Card::MetallicSliver, 1),
                ME.tapped(Card::GemhideSliver, 1),
            ]),
        // CR 707.2: a copy takes the copied object's copiable values, including abilities.
        Scenario::new("An Image of Gemhide grants itself mana after the original leaves")
            .interaction(&[Card::PhantasmalImage])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                ],
            )
            .battlefield(P1, &[Card::GemhideSliver])
            .hand(
                P0,
                &[
                    Card::PhantasmalImage,
                    Prop::Removal,
                    Prop::GreenWhiteCreature,
                ],
            )
            .library(P0, &[Card::Island; 3])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                ME.casts(Card::PhantasmalImage),
                Resolve,
                ME.picks_up_to(Card::GemhideSliver),
                ME.casts(Prop::Removal),
                Resolve,
                THEM.has(Zone::Hand, Card::GemhideSliver, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(Prop::GreenWhiteCreature),
                Resolve,
                ME.tapped(Card::GemhideSliver, 1),
                ME.controls(Prop::GreenWhiteCreature, 1),
            ]),
    ];
}
