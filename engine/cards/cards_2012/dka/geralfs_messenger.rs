// Generated from the card store by `just card header`: notes go below the end marker.
//! Geralf's Messenger {B}{B}{B}
//! Creature — Zombie, 3/2
//!
//! This creature enters tapped.
//! When this creature enters, target opponent loses 2 life.
//! Undying (When this creature dies, if it had no +1/+1 counters on it, return it to the
//! battlefield under its owner's control with a +1/+1 counter on it.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GeralfsMessenger
    .abilities(&[
        Ability::replacing(&Replacement::ENTERS_TAPPED),
        Ability::triggered(&Trigger::ENTERS)
            .target(&TargetSpec::opponent())
            .effect(&lose_life(target_player(), 2)),
        Ability::undying(),
    ])
    .card();
