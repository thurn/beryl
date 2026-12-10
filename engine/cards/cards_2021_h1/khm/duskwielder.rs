// Generated from the card store by `just card header`: notes go below the end marker.
//! Duskwielder {B}
//! Creature — Elf Berserker, 1/2
//!
//! Boast — {1}: Target opponent loses 1 life and you gain 1 life. (Activate only if this creature
//! attacked this turn and only once each turn.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Duskwielder
    .abilities(&[Ability::activated(Cost::mana(mana("{1}")))
        .target(&TargetSpec::opponent())
        .effect(&sequence(&[
            lose_life(target_player(), 1),
            gain_life(you(), 1),
        ]))
        .boast()])
    .card();
