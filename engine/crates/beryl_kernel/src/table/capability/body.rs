//! The capabilities that the instructions of a spell or ability need.
//!
//! Implements: none. Finds the mechanics a game's effects can use.

use beryl_card::{Behavior, Effect, Keywords, Objects};

use super::face::{counter_capabilities, keyword_grants};
use super::facts::facts_read_by_rule;
use super::{Capabilities, Capability};
use crate::rule_changes::RuleKind;

/// The capabilities needed by the instructions a spell or ability can carry out.
pub(super) fn body_capabilities(body: Behavior) -> Capabilities {
    match body {
        Behavior::Data(effect) => {
            let mut found = Capabilities::NONE;
            if effect.any(&|instruction| {
                matches!(instruction, Effect::AddCounters { kind, .. }
                    if kind.keywords() != Keywords::NONE)
            }) {
                found |= Capability::KeywordCounters.bit() | Capability::LayerInputs.bit();
            }
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::DealDamage {
                        to: beryl_card::Recipients::Divided { total: 3.., .. },
                        ..
                    }
                )
            }) {
                found |= Capability::DividesDamage.bit();
            }
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::ExileUntil {
                        matching: beryl_card::ExileMatch::SharesTypeWithTriggeringSpell,
                        ..
                    }
                )
            }) {
                found |= Capability::ReadsDepartedTriggeringSpell.bit();
            }
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::AddPlayerCounters { .. } | Effect::MayPayCounters { .. }
                )
            }) {
                found |= Capability::PlayerCounters.bit();
            }
            // Ninjutsu's "put this card onto the battlefield ... attacking" the same player or
            // planeswalker as the creature its cost returned, which paying the cost remembers.
            if effect.enters_attacking_what_cost_attacked() {
                found |= Capability::Ninjutsu.bit();
            }
            if copies_itself(effect) {
                found |= Capability::ReadsDepartedSpell.bit();
            }
            // A card cast face down is turned face up as a morph is, and is told apart from
            // other face-down objects the same way.
            if effect.any(&|instruction| {
                matches!(instruction, Effect::MayCast { face, .. } if *face != beryl_card::CastFace::Up)
            }) {
                found |= Capability::Morph.bit();
            }
            if effect
                .any(&|instruction| matches!(instruction, Effect::MayCast { within_x: true, .. }))
            {
                found |= Capability::SpentOnX.bit();
            }
            if effect.any(&|instruction| matches!(instruction, Effect::ChangeMana { .. })) {
                found |= Capability::ManaChanges.bit();
            }
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::EndTurn | Effect::AdditionalStep(_) | Effect::AdditionalPhases { .. }
                ) || matches!(instruction, Effect::ChangeRule { rule, .. }
                        if matches!(rule.what, beryl_card::Governed::TakeStep(_)))
            }) {
                found |= Capability::TurnStructure.bit();
            }
            found |= rule_change_capabilities(effect);
            for capability in [
                Capability::CombatRequirements,
                Capability::Deathtouch,
                Capability::Shroud,
                Capability::Hexproof,
                Capability::Stun,
            ] {
                if effect.any(&|instruction| {
                    matches!(instruction, Effect::Modify { modifications, .. }
                        if keyword_grants(modifications).contains(capability))
                        || matches!(instruction, Effect::AddCounters { kind, .. }
                            if counter_capabilities(*kind).contains(capability))
                        || matches!(instruction, Effect::PutOntoBattlefield(put)
                            if put.counters.is_some_and(|(kind, _)| {
                                counter_capabilities(kind).contains(capability)
                            }))
                }) {
                    found |= capability.bit();
                }
            }
            found
        }
        Behavior::Custom(body) if body.says().changes_turn_structure => {
            Capability::TurnStructure.bit()
        }
        Behavior::Custom(_) => Capabilities::NONE,
    }
}

/// The capabilities needed by the rule changes `effect` makes: a combat requirement or
/// restriction, and the facts a rule change reads.
fn rule_change_capabilities(effect: &Effect) -> Capabilities {
    let mut found = Capabilities::NONE;
    if effect.any(&|instruction| {
        matches!(instruction, Effect::ChangeRule { rule, .. }
            if RuleKind::of(rule).is_ok_and(RuleKind::is_combat))
            || matches!(instruction, Effect::Goad(_))
    }) {
        found |= Capability::CombatRequirements.bit();
    }
    if effect.any(&|instruction| {
        matches!(instruction, Effect::ChangeRule { rule, .. }
            if facts_read_by_rule(rule).contains(Capability::CardsDrawn))
    }) {
        found |= Capability::CardsDrawn.bit();
    }
    found
}

/// Whether `effect`, or an instruction it holds, copies the spell whose ability it is.
fn copies_itself(effect: &Effect) -> bool {
    effect.any(&|instruction| {
        matches!(
            instruction,
            Effect::CopySpell {
                spells: Objects::This,
                ..
            }
        )
    })
}
