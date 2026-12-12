//! The combat requirements, restrictions and costs to attack a game's cards may say, and the
//! shapes of them the combat declarations can check (see [CR 508.1c], see [CR 508.1d], see
//! [CR 509.1b], see [CR 509.1c]).
//!
//! [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
//! [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
//! [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
//! [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
//!
//! Implements: none. Classifies combat rule changes described by card definitions.

use vellum_card::{Governed, Objects, Players, RuleChange, When};

use super::{RuleKind, Unchecked};

/// [`RuleKind::of`] for a combat requirement, restriction or cost to attack: the shapes the
/// combat declarations find, each made with [`When::AsUsual`].
pub(super) fn of_combat(rule: &RuleChange) -> Result<RuleKind, Unchecked> {
    if rule.when != When::AsUsual {
        return Err(Unchecked::Rule);
    }
    match rule.what {
        // The combat requirements and restrictions are asked of the creature they are about,
        // so each is for "you" or for nobody, as "This creature can't block." is.
        Governed::MustBlock(Objects::This | Objects::AttachedTo) => {
            for_controller(rule, RuleKind::MustBlock)
        }
        // Of the creature with the ability, or of the creature an effect names as it
        // resolves: the card table refuses a static ability about another ([`super::registration::named_by`]).
        Governed::MustBeBlocked(_) => for_controller(rule, RuleKind::MustBeBlocked),
        Governed::BeBlocked(_) => for_controller(rule, RuleKind::BeBlocked),
        Governed::BlockedByAtLeast { .. } => for_controller(rule, RuleKind::BlockedByAtLeast),
        Governed::BlocksOnly { attackers, .. } => {
            if attackers.needs_a_resolution() || attackers.reads_source_power() {
                return Err(Unchecked::Filter);
            }
            for_controller(rule, RuleKind::BlocksOnly)
        }
        // Of the creature with the ability, or of the creatures an effect names as it resolves
        // ("target creature attacks this turn if able", "that token attacks this combat if
        // able"): the card table refuses a static ability about another, as for `MustBeBlocked`.
        Governed::MustAttack(Objects::This | Objects::Target(_) | Objects::Those) => {
            for_controller(rule, RuleKind::MustAttack)
        }
        // A requirement to attack some players, which the requirements to attack count with the
        // others. Of the creatures an effect names as it resolves, never of a static ability's
        // ([`super::number`]), and of players read for the creature's owner.
        Governed::AttacksPlayerIfAble(_) if matches!(rule.players, Players::EachOpponent) => {
            Ok(RuleKind::MustAttack)
        }
        Governed::AttacksPlayerIfAble(_) => Err(Unchecked::Players),
        // Of the creature an effect goads, never of a static ability's ([`super::registration::named_by`]).
        Governed::Goaded => for_controller(rule, RuleKind::Goaded),
        Governed::Alone {
            attack,
            block,
            creatures: Objects::This,
        } if attack || block => for_controller(rule, RuleKind::Alone),
        Governed::CombatLimit {
            attackers,
            blockers,
        } if (attackers.is_some() || blockers.is_some())
            && matches!(rule.players, Players::EachPlayer) =>
        {
            Ok(RuleKind::CombatLimit)
        }
        Governed::AttackCost(_) => for_controller(rule, RuleKind::AttackCost),
        // About other creatures than a check finds it on, a restriction on nothing, or a
        // limit for some players only.
        Governed::MustBlock(_)
        | Governed::MustAttack(_)
        | Governed::Alone { .. }
        | Governed::CombatLimit { .. }
        | Governed::CastSpells(_)
        | Governed::CastFromZone { .. }
        | Governed::EnterFromZone { .. }
        | Governed::SpellCap { .. }
        | Governed::CastNamed(_)
        | Governed::TakeStep(_)
        | Governed::ActivateLoyaltyAbilities(_)
        | Governed::Block(_)
        | Governed::UntapInUntapStep(_)
        | Governed::BlockAnyNumber(_)
        | Governed::Attack { .. }
        | Governed::ActivateAbilities { .. }
        | Governed::Counter(_)
        | Governed::PreventDamage
        | Governed::SpellCosts { .. }
        | Governed::AbilityCosts(_)
        | Governed::AlternativeCost { .. }
        | Governed::Player(_)
        | Governed::ExtraLandPlays(_)
        | Governed::PlayLandsFrom(_)
        | Governed::CastFromLibraryTop(_)
        | Governed::SpendAsAnyColor(_) => Err(Unchecked::Rule),
    }
}

/// `kind`, a change asked of the permanent it is about, if it is for "you", the permanent's
/// controller.
fn for_controller(rule: &RuleChange, kind: RuleKind) -> Result<RuleKind, Unchecked> {
    if matches!(rule.players, Players::You) {
        Ok(kind)
    } else {
        Err(Unchecked::Players)
    }
}
