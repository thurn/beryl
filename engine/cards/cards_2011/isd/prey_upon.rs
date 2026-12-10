// Generated from the card store by `just card header`: notes go below the end marker.
//! Prey Upon {G}
//! Sorcery
//!
//! Target creature you control fights target creature you don't control. (Each deals damage equal
//! to its power to the other.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PreyUpon
    .abilities(&[Ability::spell()
        .targeting(&[
            TargetSpec::permanent(creature_you_control()),
            TargetSpec::permanent(Filter::All(&[creature(), Filter::Not(&yours())])),
        ])
        .effect(&fight(target(), nth_target(1)))])
    .card();
