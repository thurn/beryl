// Generated from the card store by `just card header`: notes go below the end marker.
//! Unsummon {U}
//! Instant
//!
//! Return target creature to its owner's hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Unsummon
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&return_to_hand(target()))])
    .card();
