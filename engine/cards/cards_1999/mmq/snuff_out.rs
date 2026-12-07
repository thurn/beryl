// Generated from the card store by `just card header`: notes go below the end marker.
//! Snuff Out {3}{B}
//! Instant
//!
//! If you control a Swamp, you may pay 4 life rather than pay this spell's mana cost.
//! Destroy target nonblack creature. It can't be regenerated.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SnuffOut
    .abilities(&[Ability::spell()
        .target(&TargetSpec::permanent(Filter::All(&[
            creature(),
            Filter::Not(&Filter::Colors(Colors::BLACK)),
        ])))
        .effect(&destroy_without_regeneration(target()))])
    .casting(&[CastingOption::alternative_if(
        &exists(&permanents(Filter::All(&[
            Filter::Whose(&Players::You),
            Filter::Subtype(Subtype::Swamp),
        ]))),
        ManaCost::NONE,
        &[CostPart::Life(4)],
    )])
    .card();
