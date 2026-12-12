// Generated from the card store by `just card header`: notes go below the end marker.
//! Bloodthirsty Conqueror {3}{B}{B}
//! Creature — Vampire Knight, 5/5
//!
//! Flying, deathtouch
//! Whenever an opponent loses life, you gain that much life. (Damage causes loss of life.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BloodthirstyConqueror
    .keywords(Keywords::DEATHTOUCH.union(Keywords::FLYING))
    .abilities(&[
        Ability::triggered(&const { Trigger::loses_life(Players::EachOpponent) }).effect(
            &Effect::GainLife {
                player: you(),
                amount: Amount::Carried,
            },
        ),
    ])
    .card();
