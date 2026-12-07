// Generated from the card store by `just card header`: notes go below the end marker.
//! Crucible of Worlds {3}
//! Artifact
//!
//! You may play lands from your graveyard.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CrucibleOfWorlds
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::You,
        what: Governed::PlayLandsFrom(Zone::Graveyard),
        when: When::AsUsual,
    })])
    .card();
