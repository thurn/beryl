//! The capabilities that the instructions of a spell or ability need.
//!
//! Implements: none. Finds the mechanics a game's effects can use.

use core::cell::Cell;

use vellum_card::{Behavior, Effect, Objects};

use super::face::keyword_grants;
use super::facts::facts_read_by_rule;
use super::{Capabilities, Capability};
use crate::rule_changes::RuleKind;

/// The capabilities needed by the instructions a spell or ability can carry out.
pub(super) fn body_capabilities(body: Behavior) -> Capabilities {
    match body {
        Behavior::Data(effect) => {
            let mut found = Capabilities::NONE;
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::DealDamage {
                        to: vellum_card::Recipients::Divided { total: 3.., .. },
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
                        matching: vellum_card::ExileMatch::SharesTypeWithTriggeringSpell,
                        ..
                    }
                )
            }) {
                found |= Capability::ReadsDepartedTriggeringSpell.bit();
            }
            // A card exiled face down has no characteristics (see CR 406.3a), which the reads
            // of an object off the battlefield ask only in a game with this bit.
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::Keyword(vellum_card::KeywordEffect::ExileFaceDown(_))
                        | Effect::Search {
                            found: vellum_card::Found::ExileFaceDown,
                            ..
                        }
                        | Effect::SearchZones {
                            found: vellum_card::Found::ExileFaceDown,
                            ..
                        }
                )
            }) {
                found |= Capability::OtherZoneCharacteristics.bit();
            }
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::AddPlayerCounters { .. }
                        | Effect::Proliferate
                        | Effect::MayPayCounters { .. }
                        | Effect::MayPayAnyCounters { .. }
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
            // other face-down objects the same way; so is a manifested or cloaked one.
            if effect.any(&casts_face_down) {
                found |= Capability::Morph.bit();
            }
            if effect
                .any(&|instruction| matches!(instruction, Effect::MayCast { within_x: true, .. }))
            {
                found |= Capability::SpentOnX.bit();
            }
            found |= walked_capabilities(effect);
            if effect.any(&|instruction| {
                matches!(
                    instruction,
                    Effect::EndTurn | Effect::AdditionalStep(_) | Effect::AdditionalPhases { .. }
                ) || matches!(instruction, Effect::ChangeRule { rule, .. }
                        if matches!(rule.what, vellum_card::Governed::TakeStep(_)))
            }) {
                found |= Capability::TurnStructure.bit();
            }
            found |= rule_change_capabilities(effect);
            let granted = Cell::new(Capabilities::NONE);
            effect.any(&|instruction| {
                granted.set(granted.get() | keyword_grants(instruction.modifications()));
                false
            });
            found | granted.get()
        }
        Behavior::Custom(body) if body.says().changes_turn_structure => {
            Capability::TurnStructure.bit()
        }
        Behavior::Custom(_) => Capabilities::NONE,
    }
}

/// Mana changes, skipped untaps, pairing, unattachments, day and night, and effects that end on
/// a change of control, found in one walk of `effect`'s instructions.
/// Mana changes, skipped untaps, unattachments, day and night, and effects and designations that end on a change of control, found in one walk
/// of `effect`'s instructions.
fn walked_capabilities(effect: &Effect) -> Capabilities {
    let walked = Cell::new(Capabilities::NONE);
    effect.any(&|instruction| {
        if let Effect::ChangeMana { change, .. } = instruction {
            walked.set(walked.get() | super::mana_change_capabilities(change));
        } else if let Effect::SkipNextUntap(_) = instruction {
            walked.set(walked.get() | Capability::SkipsUntap.bit());
        } else if let Effect::Keyword(vellum_card::KeywordEffect::Pair { .. }) = instruction {
            walked.set(walked.get() | Capability::Soulbond.bit());
        } else if let Effect::Unattach(_) = instruction {
            // An unattached Equipment's state-based checks (see CR 704.5n).
            walked.set(walked.get() | Capability::AttachmentStateChecks.bit());
        } else if let Effect::ChangeSpeed { .. } = instruction {
            // Speed is kept among the player marks (see CR 702.179c).
            walked.set(walked.get() | Capability::Speed.bit() | Capability::PlayerMarks.bit());
        } else if let Effect::RingTempts(_) = instruction {
            // A Ring-bearer stops being one once another player controls it (see CR 701.54a).
            walked.set(walked.get() | Capability::EndsOnLostControl.bit());
        } else if let Effect::ItBecomes(_) = instruction {
            // Day and night are kept among the player marks (see CR 732.2).
            walked.set(walked.get() | Capability::DayNight.bit() | Capability::PlayerMarks.bit());
        } else if let Effect::Modify {
            duration: vellum_card::Duration::WhileControlled,
            ..
        }
        | Effect::ChangeText {
            duration: vellum_card::Duration::WhileControlled,
            ..
        } = instruction
        {
            walked.set(walked.get() | Capability::EndsOnLostControl.bit());
        }
        false
    });
    walked.get()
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
    let facts = Cell::new(Capabilities::NONE);
    effect.any(&|instruction| {
        if let Effect::ChangeRule { rule, .. } = instruction {
            facts.set(facts.get() | facts_read_by_rule(rule));
        }
        false
    });
    found | facts.get()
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

/// Whether an instruction casts a card face down ([`vellum_card::CastFace::DownTurnedUpWhenUsed`]).
fn casts_face_down(instruction: &Effect) -> bool {
    matches!(
        instruction,
        Effect::MayCast {
            face: vellum_card::CastFace::DownTurnedUpWhenUsed,
            ..
        } | Effect::Manifest(_)
    )
}
