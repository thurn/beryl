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
