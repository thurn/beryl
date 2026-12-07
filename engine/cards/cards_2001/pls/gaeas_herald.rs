// Generated from the card store by `just card header`: notes go below the end marker.
//! Gaea's Herald {1}{G}
//! Creature — Elf, 1/1
//!
//! Creature spells can't be countered.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GaeasHerald
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::EachPlayer,
        what: Governed::Counter(Objects::All {
            zone: Zone::Stack,
            filter: Filter::Types(Types::CREATURE),
        }),
        when: When::Never,
    })])
    .card();
