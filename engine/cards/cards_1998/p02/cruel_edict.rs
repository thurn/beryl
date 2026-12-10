// Generated from the card store by `just card header`: notes go below the end marker.
//! Cruel Edict {1}{B}
//! Sorcery
//!
//! Target opponent sacrifices a creature of their choice.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CruelEdict
    .abilities(&[Ability::spell()
        .target(&TargetSpec::opponent())
        .effect(&sacrifice_chosen(target_player(), creature(), 1))])
    .card();
