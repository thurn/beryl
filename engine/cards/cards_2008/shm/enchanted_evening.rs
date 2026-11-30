// Generated from the card store by `just card header`: notes go below the end marker.
//! Enchanted Evening {3}{W/U}{W/U}
//! Enchantment
//!
//! All permanents are enchantments in addition to their other types.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EnchantedEvening
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(Filter::Any),
        condition: None,
        modifications: &[Modification::AddTypes(Types::ENCHANTMENT)],
    })])
    .card();
