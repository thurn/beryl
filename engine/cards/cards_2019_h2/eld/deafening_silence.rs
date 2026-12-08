// Generated from the card store by `just card header`: notes go below the end marker.
//! Deafening Silence {W}
//! Enchantment
//!
//! Each player can't cast more than one noncreature spell each turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DeafeningSilence
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::EachPlayer,
        what: Governed::SpellCap {
            spells: Filter::Not(&Filter::Types(Types::CREATURE)),
            limit: 1,
        },
        when: When::Never,
    })])
    .card();
