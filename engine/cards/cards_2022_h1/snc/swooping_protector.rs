// Generated from the card store by `just card header`: notes go below the end marker.
//! Swooping Protector {3}{W}
//! Creature — Bird Citizen, 2/1
//!
//! Flash
//! Flying
//! This creature enters with a shield counter on it. (If it would be dealt damage or destroyed,
//! remove a shield counter from it instead.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SwoopingProtector
    .keywords(Keywords::FLASH.union(Keywords::FLYING))
    .abilities(&[Ability::replacing(&Replacement::enters_with_counters(
        CounterKind::Shield,
        &Amount::Fixed(1),
    ))])
    .card();
