// Generated from the card store by `just card header`: notes go below the end marker.
//! Cataclysm {2}{W}{W}
//! Sorcery
//!
//! Each player chooses from among the permanents they control an artifact, a creature, an
//! enchantment, and a land, then sacrifices the rest.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Cataclysm
    .abilities(&[Ability::spell().effect(&keep_by_type_sacrifice_rest(
        Players::EachPlayer,
        Filter::Any,
        &[
            Types::ARTIFACT,
            Types::CREATURE,
            Types::ENCHANTMENT,
            Types::LAND,
        ],
    ))])
    .card();
