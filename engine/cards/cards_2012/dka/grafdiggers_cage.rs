// Generated from the card store by `just card header`: notes go below the end marker.
//! Grafdigger's Cage {1}
//! Artifact
//!
//! Creature cards in graveyards and libraries can't enter the battlefield.
//! Players can't cast spells from graveyards or libraries.
// End of the generated card header.

use crate::prelude::*;

const ZONES: ZoneSet = ZoneSet::GRAVEYARD.union(ZoneSet::of(Zone::Library));

pub static CARD: CardDef = Printed::GrafdiggersCage
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::EnterFromZone {
                objects: creature(),
                from: ZONES,
            },
            when: When::Never,
        }),
        Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::CastFromZone {
                zones: ZONES,
                spells: Filter::Any,
            },
            when: When::Never,
        }),
    ])
    .card();
