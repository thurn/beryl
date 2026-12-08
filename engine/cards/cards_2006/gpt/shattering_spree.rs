// Generated from the card store by `just card header`: notes go below the end marker.
//! Shattering Spree {R}
//! Sorcery
//!
//! Replicate {R} (When you cast this spell, copy it for each time you paid its replicate cost. You
//! may choose new targets for the copies.)
//! Destroy target artifact.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ShatteringSpree
    .casting(&[CastingOption::Replicate(mana("{R}"))])
    .abilities(&[
        Ability::replicate(),
        Ability::spell()
            .target(&TargetSpec::one(
                TargetKind::Permanent,
                Filter::Types(Types::ARTIFACT),
            ))
            .effect(&destroy(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("A regenerated artifact creature survives Shattering Spree")
                .hand(P0, &[Prop::Regeneration, Card::ShatteringSpree])
                .battlefield(P0, &[Card::Plains, Card::Mountain])
                .battlefield(P1, &[Prop::ColorlessCreature])
                .actions(&[
                    ME.casts(Prop::Regeneration),
                    Resolve,
                    ME.casts(Card::ShatteringSpree),
                    Resolve,
                    THEM.controls(Prop::ColorlessCreature, 1),
                    THEM.tapped(Prop::ColorlessCreature, 1),
                ]),
        ];
}
