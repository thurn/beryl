// Generated from the card store by `just card header`: notes go below the end marker.
//! Power Artifact {U}{U}
//! Enchantment — Aura
//!
//! Enchant artifact
//! Enchanted artifact's activated abilities cost {2} less to activate. This effect can't reduce the
//! mana in that cost to less than one mana.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PowerArtifact
    .abilities(&[
        Ability::spell().target(&TargetSpec::one(
            TargetKind::Permanent,
            Filter::Types(Types::ARTIFACT),
        )),
        Ability::rule_change(&RuleChange::ability_costs(
            Players::EachPlayer,
            AbilityCost {
                sources: AbilitySources::AttachedTo,
                mana_abilities: true,
                less: 2,
                min_mana: 1,
            },
        )),
    ])
    .card();
