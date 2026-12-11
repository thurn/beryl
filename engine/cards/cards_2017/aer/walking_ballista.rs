// Generated from the card store by `just card header`: notes go below the end marker.
//! Walking Ballista {X}{X}
//! Artifact Creature — Construct, 0/0
//!
//! This creature enters with X +1/+1 counters on it.
//! {4}: Put a +1/+1 counter on this creature.
//! Remove a +1/+1 counter from this creature: It deals 1 damage to any target.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WalkingBallista
    .abilities(&[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::PlusOne,
            &Amount::X,
        )),
        Ability::activated(Cost::mana(mana("{4}"))).effect(&add_counters(
            this(),
            CounterKind::PlusOne,
            1,
        )),
        Ability::activated(Cost::part(&CostPart::remove(CounterKind::PlusOne)))
            .target(&TargetSpec::any_target())
            .effect(&deal_damage_to_any_target(1)),
    ])
    .card();
