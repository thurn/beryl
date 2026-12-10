// Generated from the card store by `just card header`: notes go below the end marker.
//! Ajani's Pridemate {1}{W}
//! Creature — Cat Soldier, 2/2
//!
//! Whenever you gain life, put a +1/+1 counter on this creature.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::AjanisPridemate
    .abilities(&[Ability::triggered(&Trigger::YOU_GAIN_LIFE).effect(&add_counters(
        Objects::This,
        CounterKind::PlusOne,
        1,
    ))])
    .card();
