// Generated from the card store by `just card header`: notes go below the end marker.
//! Hibernation Sliver {U}{B}
//! Creature — Sliver, 2/2
//!
//! All Slivers have "Pay 2 life: Return this permanent to its owner's hand."
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::HibernationSliver
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(Filter::Subtype(Subtype::Sliver)),
        condition: None,
        modifications: &[Modification::grant(0)],
    })])
    .grants(&[
        Ability::activated(Cost::of_parts(&[CostPart::Life(2)])).effect(&return_to_hand(this()))
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 608.2b: a spell with no legal targets does not resolve.
        Scenario::new("Returning a Sliver in response leaves the removal spell without a target")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[Card::HibernationSliver, Card::Mountain])
            .hand(P0, &[Card::LightningBolt])
            .actions(&[
                ME.casts(Card::LightningBolt),
                ME.targets(Card::HibernationSliver),
                Action::activate_granted(P0, Card::HibernationSliver, 0),
                Resolve,
                ME.life(18),
                ME.has(Zone::Hand, Card::HibernationSliver, 1),
                Resolve,
                ME.has(Zone::Graveyard, Card::LightningBolt, 1),
            ]),
        // CR 613.1f: Dress Down removes abilities in layer 6. Once it leaves, the
        // Sliver's ability applies again.
        Scenario::new("Dress Down stops Sliver grants until it leaves")
            .interaction(&[Card::DressDown])
            .battlefield(
                P0,
                &[
                    Card::HibernationSliver,
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Card::DressDown, Prop::Artifact])
            .library(P0, &[Prop::Instant; 4])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                ME.casts(Card::DressDown),
                Resolve,
                Resolve,
                ME.deciding(DecisionKind::Priority, 2),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::PrecombatMain),
                ME.has(Zone::Graveyard, Card::DressDown, 1),
                ME.deciding(DecisionKind::Priority, 3),
            ]),
        // CR 613.1d changes the creature type before CR 613.1f adds and removes abilities.
        Scenario::new("A Sliver made an Elk is not granted abilities by a later Sliver")
            .interaction(&[Card::OkoThiefOfCrowns])
            .battlefield(
                P0,
                &[
                    Card::HibernationSliver,
                    Card::OkoThiefOfCrowns,
                    Card::Island,
                    Card::Swamp,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Card::HibernationSliver, Prop::Artifact])
            .actions(&[
                ME.activates(Card::OkoThiefOfCrowns, 1),
                Resolve,
                ME.has_subtype(Card::HibernationSliver, Subtype::Elk, true),
                ME.has_subtype(Card::HibernationSliver, Subtype::Sliver, false),
                ME.casts(Card::HibernationSliver),
                Resolve,
                ME.deciding(DecisionKind::Priority, 3),
            ]),
        // CR 613.8: the Sliver's grant depends on Humility removing its ability in layer 6.
        Scenario::new("Humility removes a Sliver's ability regardless of entry order")
            .interaction(&[
                Card::Humility,
                Card::GemhideSliver,
                Card::NecroticSliver,
                Card::HarmonicSliver,
                Card::AcidicSliver,
            ])
            .battlefield(
                P0,
                &[
                    Card::HibernationSliver,
                    Card::GemhideSliver,
                    Card::NecroticSliver,
                    Card::HarmonicSliver,
                    Card::AcidicSliver,
                    Card::Humility,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Prop::Artifact])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        // CR 613.8 applies the dependency even when the Sliver entered after Humility.
        Scenario::new("A Sliver entering after Humility grants no abilities")
            .interaction(&[Card::Humility])
            .battlefield(
                P0,
                &[Card::Humility, Card::Island, Card::Swamp, Card::Plains],
            )
            .hand(P0, &[Card::HibernationSliver, Prop::Artifact])
            .actions(&[
                ME.casts(Card::HibernationSliver),
                Resolve,
                ME.controls(Card::HibernationSliver, 1),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        Scenario::new("non-Sliver permanent does not gain the ability")
            .battlefield(P0, &[Card::HibernationSliver, Prop::Vanilla])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
