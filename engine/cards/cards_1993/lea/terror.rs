// Generated from the card store by `just card header`: notes go below the end marker.
//! Terror {1}{B}
//! Instant
//!
//! Destroy target nonartifact, nonblack creature. It can't be regenerated.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Terror
    .abilities(&[Ability::spell()
        .target(&TargetSpec::permanent(Filter::All(&[
            creature(),
            Filter::Not(&Filter::Types(Types::ARTIFACT)),
            Filter::Not(&Filter::Colors(Colors::BLACK)),
        ])))
        .effect(&destroy_without_regeneration(target()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
