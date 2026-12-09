// Generated from the card store by `just card header`: notes go below the end marker.
//! Frost Breath {2}{U}
//! Instant
//!
//! Tap up to two target creatures. Those creatures don't untap during their controller's next untap
//! step.
// End of the generated card header.

use crate::prelude::*;

// "Those creatures" are the targets, tapped or not: a target that was tapped already stays
// tapped and still skips its controller's next untap step (the card's ruling).
pub static CARD: CardDef = Printed::FrostBreath
    .abilities(&[Ability::spell()
        .target(&TargetSpec::up_to(2, TargetKind::Permanent, creature()))
        .effect(&sequence(&[
            Effect::Tap(target()),
            skip_next_untap(target()),
        ]))])
    .card();
