// Generated from the card store by `just card header`: notes go below the end marker.
//! Scar {B/R}
//! Instant
//!
//! Put a -1/-1 counter on target creature.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Scar
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&add_counters(target(), CounterKind::MinusOne, 1))])
    .card();
