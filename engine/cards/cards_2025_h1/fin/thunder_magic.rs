// Generated from the card store by `just card header`: notes go below the end marker.
//! Thunder Magic {R}
//! Instant
//!
//! Tiered (Choose one additional cost.)
//! • Thunder — {0} — Thunder Magic deals 2 damage to target creature.
//! • Thundara — {3} — Thunder Magic deals 4 damage to target creature.
//! • Thundaga — {5}{R} — Thunder Magic deals 8 damage to target creature.
// End of the generated card header.

use crate::prelude::*;

const CREATURE: &[TargetSpec] = &[TargetSpec::creature()];

const fn damage(amount: u8) -> Effect {
    Effect::DealDamage {
        to: Recipients::Permanents(target()),
        amount: Amount::Fixed(amount),
    }
}

pub static CARD: CardDef = Printed::ThunderMagic
    .abilities(&[Ability::modal(&Modal::tiered(&[
        Mode::new(&damage(2), CREATURE).costed(ManaCost::NONE, Some("Thunder")),
        Mode::new(&damage(4), CREATURE).costed(mana("{3}"), Some("Thundara")),
        Mode::new(&damage(8), CREATURE).costed(mana("{5}{R}"), Some("Thundaga")),
    ]))])
    .card();
