// Generated from the card store by `just card header`: notes go below the end marker.
//! Shatter {1}{R}
//! Instant
//!
//! Destroy target artifact.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Shatter
    .abilities(&[Ability::spell()
        .target(&TargetSpec::one(
            TargetKind::Permanent,
            Filter::Types(Types::ARTIFACT),
        ))
        .effect(&destroy(target()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SHATTER: &str = Card::Shatter;
    const THOPTER: &str = Card::Ornithopter;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Shatter allows its target to regenerate")
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .hand(P0, &[SHATTER])
            .battlefield(P1, &[THOPTER, Card::Plains])
            .hand(P1, &[Prop::Regeneration])
            .actions(&[
                ME.casts(SHATTER),
                THEM.casts(Prop::Regeneration),
                Resolve,
                THEM.controls(THOPTER, 1),
                THEM.tapped(THOPTER, 1),
            ]),
    ];
}
