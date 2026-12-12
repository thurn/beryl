//! Numbering the rule changes named by a card and its mana riders.

use vellum_card::{Ability, AbilityKind, CardDef, Filter, Governed, Objects, RuleChange};

use crate::event::Replaces;

use super::filters::reads_block_rule_source;
use super::{RuleChanges, RuleKind, Unchecked};

/// Numbers the rule changes the abilities of a card's faces name, or of the abilities they
/// grant, and gives [`Replaces::PLAYER_RULE_CHANGE`] if a static ability of it makes one for
/// players. Or the first of them the rules cannot check.
pub(crate) fn number(def: &CardDef, rules: &mut RuleChanges) -> Result<Replaces, Unchecked> {
    let mut mask = Replaces::NONE;
    for face in def.faces {
        for ability in face.abilities.iter().chain(face.grants) {
            mask |= named_by(ability, rules)?;
            if let Some(rider) = ability.spend().and_then(|restriction| restriction.rider) {
                number_rider(rider, rules)?;
            }
        }
    }
    Ok(mask)
}

/// Numbers the rider of a mana ability's restriction, a rule change the mana starts on the
/// spell it is spent on (see [CR 106.6]): "Some spells or abilities that produce mana ... have an
/// additional effect that affects the spell or ability that mana is spent on". So it is one
/// asked of an object.
///
/// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
fn number_rider(rider: &'static RuleChange, rules: &mut RuleChanges) -> Result<(), Unchecked> {
    if RuleKind::of(rider)?.of_players() {
        return Err(Unchecked::Rule);
    }
    rules.number(rider)?;
    Ok(())
}

/// Numbers the rule changes `ability` names and gives [`Replaces::PLAYER_RULE_CHANGE`]
/// if it is a static ability's rule for players.
pub(super) fn named_by(ability: &Ability, rules: &mut RuleChanges) -> Result<Replaces, Unchecked> {
    let mut replaces = Replaces::NONE;
    ability.try_for_each_rule(|rule| {
        replaces |= number_for(ability, rule, rules)?;
        Ok(())
    })?;
    Ok(replaces)
}

fn number_for(
    ability: &Ability,
    rule: &'static RuleChange,
    rules: &mut RuleChanges,
) -> Result<Replaces, Unchecked> {
    let first = rules.id(rule).is_none();
    let id = rules.number(rule)?;
    let kind = RuleKind::of(rule)?;
    let of_players = kind.of_players();
    let is_static = ability.kind() == AbilityKind::Static;
    // Only the static ability of the blocker itself keeps its reader on the blocker.
    if let Governed::BlocksOnly {
        blockers,
        attackers,
    } = rule.what
        && !(is_static && blockers == Objects::This)
        && reads_block_rule_source(*attackers)
    {
        return Err(Unchecked::Filter);
    }
    match (is_static, of_players) {
        (true, true)
            if ability
                .condition()
                .is_some_and(|condition| !crate::static_ability::supports_condition(condition)) =>
        {
            Err(Unchecked::Condition)
        }
        // A resolved effect has no permanent whose chosen value it could read.
        (false, _)
            if kind.reads_its_maker()
                || matches!(
                    rule.what,
                    Governed::SpellCosts {
                        spells: Filter::HasChosenName,
                        ..
                    }
                ) =>
        {
            Err(Unchecked::Rule)
        }
        // A requirement to attack some players reads them for the creature's owner, which
        // only a resolved effect says.
        (true, false) if matches!(rule.what, Governed::AttacksPlayerIfAble(_)) => {
            Err(Unchecked::Rule)
        }
        // A static ability's combat rule is found on the creature with it or the one it is
        // attached to, never on a creature another object names. "Can't be blocked by
        // creatures with greater power" may be said of the creatures a filter accepts too:
        // the declaration of blockers reads the permanents and emblems that say it (the rules'
        // `greater_power_cant_block`).
        (true, false)
            if kind.started_on_a_permanent()
                && !matches!(rule.what.about(), Some(Objects::This | Objects::AttachedTo))
                && !matches!(
                    rule.what,
                    Governed::NotBlockedByGreaterPower(Objects::All {
                        zone: vellum_card::Zone::Battlefield,
                        ..
                    })
                ) =>
        {
            Err(Unchecked::Rule)
        }
        (true, true) => Ok(Replaces::PLAYER_RULE_CHANGE),
        // Asked of the permanent, with its condition, as the rule is applied.
        (true, false) => {
            rules.keep_condition(id, ability.condition(), first)?;
            Ok(Replaces::NONE)
        }
        // Started by the ability's effect, on the players it names as it resolves.
        (false, true) => Ok(Replaces::NONE),
        // Started by the ability's effect, as an Effects entry on each creature it is about,
        // which the combat declarations find (the rules' `combat_rules_on`).
        (false, false) if matches!(kind, RuleKind::CantAttack) => {
            if matches!(
                rule.what,
                Governed::Attack {
                    attackers: Objects::Target(_),
                    unless_defender_controls: None
                }
            ) {
                Ok(Replaces::NONE)
            } else {
                Err(Unchecked::Rule)
            }
        }
        (false, false) if kind.started_on_a_permanent() => Ok(Replaces::NONE),
        (false, false) => Err(Unchecked::Rule),
    }
}
