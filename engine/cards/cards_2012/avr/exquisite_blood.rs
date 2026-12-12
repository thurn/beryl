// Generated from the card store by `just card header`: notes go below the end marker.
//! Exquisite Blood {4}{B}
//! Enchantment
//!
//! Whenever an opponent loses life, you gain that much life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ExquisiteBlood
    .abilities(&[
        Ability::triggered(&const { Trigger::loses_life(Players::EachOpponent) }).effect(
            &Effect::GainLife {
                player: you(),
                amount: Amount::Carried,
            },
        ),
    ])
    .card();
