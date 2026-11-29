// Generated from the card store by `just card header`: notes go below the end marker.
//! Muscle Sliver {1}{G}
//! Creature — Sliver, 1/1
//!
//! All Sliver creatures get +1/+1.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MuscleSliver
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(Filter::All(&[creature(), Filter::Subtype(Subtype::Sliver)])),
        condition: None,
        modifications: &[Modification::ModifyPt(1, 1)],
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 704.5g: lethal damage destroys a creature as a state-based action.
        Scenario::new("A damaged Sliver dies when Muscle Sliver's bonus ends")
            .interaction(&[Card::HibernationSliver, Card::LightningBolt])
            .battlefield(
                P0,
                &[
                    Card::MuscleSliver,
                    Card::MuscleSliver,
                    Card::HibernationSliver,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .hand(P0, &[Card::LightningBolt, Card::LightningBolt])
            .actions(&[
                ME.pt(Card::MuscleSliver, 3, 3),
                ME.pt(Card::HibernationSliver, 4, 4),
                ME.casts(Card::LightningBolt),
                ME.targets(Card::HibernationSliver),
                Resolve,
                ME.controls(Card::HibernationSliver, 1),
                ME.casts(Card::LightningBolt),
                ME.targets(Card::MuscleSliver),
                Resolve,
                ME.controls(Card::MuscleSliver, 1),
                ME.has(Zone::Graveyard, Card::HibernationSliver, 1),
            ]),
    ];
}
