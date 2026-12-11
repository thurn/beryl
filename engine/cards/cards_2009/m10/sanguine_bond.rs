// Generated from the card store by `just card header`: notes go below the end marker.
//! Sanguine Bond {3}{B}{B}
//! Enchantment
//!
//! Whenever you gain life, target opponent loses that much life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SanguineBond
    .abilities(&[Ability::triggered(&Trigger::YOU_GAIN_LIFE)
        .target(&TargetSpec::opponent())
        .effect(&Effect::LoseLife {
            player: target_player(),
            amount: Amount::Carried,
        })])
    .card();
