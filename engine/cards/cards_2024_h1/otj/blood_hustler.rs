// Generated from the card store by `just card header`: notes go below the end marker.
//! Blood Hustler {1}{B}
//! Creature — Vampire Rogue, 1/1
//!
//! Whenever you commit a crime, put a +1/+1 counter on this creature. This ability triggers only
//! once each turn. (Targeting opponents, anything they control, and/or cards in their graveyards is
//! a crime.)
//! {3}{B}: Target opponent loses 1 life and you gain 1 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BloodHustler
    .abilities(&[
        Ability::triggered(&Trigger::YOU_COMMIT_A_CRIME)
            .effect(&add_counters(this(), CounterKind::PlusOne, 1))
            .triggers_once_each_turn(),
        Ability::activated(Cost::mana(mana("{3}{B}")))
            .target(&TargetSpec::opponent())
            .effect(&sequence(&[
                lose_life(target_player(), 1),
                gain_life(you(), 1),
            ])),
    ])
    .card();
