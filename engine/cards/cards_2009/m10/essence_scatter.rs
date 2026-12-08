// Generated from the card store by `just card header`: notes go below the end marker.
//! Essence Scatter {1}{U}
//! Instant
//!
//! Counter target creature spell.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EssenceScatter
    .abilities(&[Ability::spell()
        .target(&TargetSpec::one(
            TargetKind::Spell,
            Filter::Types(Types::CREATURE),
        ))
        .effect(&counter(target()))])
    .card();
