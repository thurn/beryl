//! The game facts tracked for an ability that reads them.
//!
//! Implements: none. Finds the state a game's abilities read.

use vellum_card::{
    Ability, AbilityKind, Amount, Condition, CostPart, Draws, Filter, Governed, Limit, Node,
    Objects, PlayerRules, Players, RuleChange, TriggerEvent, Zone,
};

use super::face::counter_capabilities;
use super::{Capabilities, Capability};

/// The facts an ability reads and the counter capabilities of any counters it places, whether
/// they appear in its body, its modes, its replacement effect or its conditions.
pub(super) fn facts_read_by(ability: &Ability) -> Capabilities {
    let mut found = ability
        .rule()
        .map_or(Capabilities::NONE, facts_read_by_rule);
    if ability.cost_reduction().is_some() {
        found |= Capability::AbilityCostReduction.bit();
    }
    if ability.limit() != Limit::None
        || ability.kind() == AbilityKind::Activated && ability.condition().is_some()
    {
        found |= limit_facts(ability.limit());
    }
    if ability.trigger().is_some_and(|trigger| trigger.batched) {
        found |= Capability::BatchedZoneTriggers.bit();
    }
    if ability.copies_permanent_source() {
        found |= Capability::CopiesPermanentSource.bit();
    }
    if ability
        .trigger()
        .is_some_and(|trigger| trigger.cast_number.is_some())
    {
        found |= Capability::SpellsCast.bit();
    }
    if ability.trigger().is_some_and(|trigger| {
        matches!(
            trigger.event,
            TriggerEvent::Draws(Draws::ExceptFirstInDrawStep)
        )
    }) {
        found |= Capability::DrewInDrawStep.bit();
    }
    if ability
        .trigger()
        .is_some_and(|trigger| matches!(trigger.event, TriggerEvent::Draws(Draws::Nth(_))))
    {
        found |= Capability::CardsDrawn.bit();
    }
    // The life each player lost this turn is how the rules find what all the combat damage
    // of a step made a player lose, for "whenever an opponent loses life".
    if ability
        .trigger()
        .is_some_and(|trigger| trigger.event == TriggerEvent::LosesLife)
    {
        found |= Capability::LifeLost.bit();
    }
    if ability.cost().parts().iter().any(is_counter_payment) {
        found |= Capability::PlayerCounters.bit();
    }
    if let Some(condition) = ability.layer().and_then(|layer| layer.condition.as_ref()) {
        condition.walk(&mut |node| {
            if matches!(
                node,
                Node::Condition(Condition::Monstrous(_) | Condition::Renowned(_))
            ) {
                found |= Capability::DesignatedAbilities.bit();
            }
        });
    }
    let works_on_stack =
        ability.kind() == AbilityKind::Triggered && ability.zones().contains(Zone::Stack);
    ability.walk(&mut |node| found |= facts_read_by_node(node, works_on_stack));
    found
}

/// What an activation limit, or an activated ability's "Activate only if", reads: the
/// abilities used, and for boast whether its creature attacked, for power-up whether its
/// permanent entered this turn and the cost it reduces.
#[cold]
#[inline(never)]
fn limit_facts(limit: Limit) -> Capabilities {
    let used = Capability::AbilityUsedThisTurn.bit();
    match limit {
        Limit::Boast => used | Capability::AttackedThisTurn.bit(),
        Limit::PowerUp => {
            used | Capability::AbilityCostReduction.bit() | Capability::EnteredThisTurn.bit()
        }
        Limit::None | Limit::OnceEachTurn | Limit::Exhaust => used,
    }
}

pub(super) fn facts_read_by_condition(condition: &Condition) -> Capabilities {
    let mut found = Capabilities::NONE;
    condition.walk(&mut |node| found |= facts_read_by_node(node, false));
    found
}

fn facts_read_by_node(node: Node<'_>, works_on_stack: bool) -> Capabilities {
    match node {
        Node::Condition(Condition::AbilityNotUsedThisTurn) => Capability::AbilityUsedThisTurn.bit(),
        Node::Condition(Condition::EchoDue) => Capability::Echo.bit(),
        Node::Condition(Condition::EnteredThisTurn(_)) | Node::Filter(Filter::EnteredThisTurn) => {
            Capability::EnteredThisTurn.bit()
        }
        Node::Condition(Condition::GainedLifeThisTurn(_)) => Capability::LifeGained.bit(),
        Node::Condition(Condition::DealtDamageThisTurn(_)) => Capability::DealtDamageThisTurn.bit(),
        Node::Amount(Amount::Speed(_)) => Capability::Speed.bit() | Capability::PlayerMarks.bit(),
        Node::Condition(Condition::ItIs(_)) => {
            Capability::DayNight.bit() | Capability::PlayerMarks.bit()
        }
        Node::Amount(Amount::SpellsCastThisGame(_)) => Capability::SpellsCastThisGame.bit(),
        Node::Amount(Amount::SpellsCast(_) | Amount::SpellsCastBefore) => {
            Capability::SpellsCast.bit()
        }
        Node::Amount(Amount::TimesReplicated) => Capability::Replicate.bit(),
        Node::Amount(Amount::ManaValue(Objects::This)) if works_on_stack => {
            Capability::ReadsDepartedSpell.bit()
        }
        Node::Amount(Amount::PlayerCounters(..)) => Capability::PlayerCounters.bit(),
        Node::Amount(Amount::CardsDrawn(_)) => Capability::CardsDrawn.bit(),
        Node::Amount(Amount::ColorsSpent) => Capability::ColorsSpent.bit(),
        Node::Amount(Amount::ManaSpent(Objects::This))
        | Node::Condition(Condition::SpentMana(_)) => Capability::ManaSpent.bit(),
        Node::Amount(Amount::ManaSpent(_)) => {
            Capability::ManaSpent.bit() | Capability::ManaSpentOnAnySpell.bit()
        }
        Node::Condition(Condition::DrewInDrawStep(_)) => Capability::DrewInDrawStep.bit(),
        Node::Condition(Condition::AttackedThisTurn(_)) => Capability::AttackersDeclared.bit(),
        Node::Condition(Condition::LostLifeThisTurn(_)) => Capability::LifeLost.bit(),
        Node::Condition(Condition::PermanentLeftBattlefield(_)) => {
            Capability::LeftBattlefield.bit()
        }
        Node::Filter(Filter::AttackedThisTurn) => Capability::AttackedThisTurn.bit(),
        Node::Condition(Condition::CastSpellOfColor(..)) => Capability::SpellColorsCast.bit(),
        Node::Condition(Condition::Cast(_)) => Capability::RemembersCast.bit(),
        Node::Filter(Filter::ManaValueAtMostPower | Filter::PowerLessThanThis) => {
            Capability::ReadsSourcePower.bit()
        }
        Node::Filter(Filter::ManaValueIs(_) | Filter::ManaValueAtMostOf(_)) => {
            Capability::ManaValueAmount.bit()
        }
        Node::Filter(Filter::SameNameAs(_) | Filter::HasChosenName) => Capability::SameName.bit(),
        Node::Objects(Objects::Convoked) => Capability::ReadsConvokers.bit(),
        Node::Objects(Objects::Paid(_)) => Capability::ReadsPaid.bit(),
        Node::Filter(Filter::Saddled) => Capability::ReadsSaddled.bit(),
        Node::Objects(Objects::DrawnThisTurn(_)) => Capability::DrawnMemo.bit(),
        Node::Players(Players::ControllerOf(Objects::TriggeredOn))
        | Node::Amount(
            Amount::Power(Objects::TriggeredOn) | Amount::Toughness(Objects::TriggeredOn),
        ) => Capability::ReadsTriggeringController.bit(),
        Node::PlacedCounter(kind) => counter_capabilities(kind),
        Node::Filter(_)
        | Node::Amount(_)
        | Node::Condition(_)
        | Node::Objects(_)
        | Node::Players(_) => Capabilities::NONE,
    }
}

/// The facts a rule change reads: a limit of one card drawn each turn reads how many cards each
/// player it applies to drew this turn.
pub(super) fn facts_read_by_rule(rule: &RuleChange) -> Capabilities {
    let mut found = Capabilities::when(rule.limits_cast_mana_value(), Capability::DynamicCastLimit);
    if let Governed::SpellCap { spells, .. } = rule.what {
        found |= if spells == Filter::Any {
            Capability::SpellsCast.bit()
        } else {
            Capability::NoncreatureSpellsCast.bit()
        };
    }
    found |= Capabilities::when(
        matches!(rule.what, Governed::AbilityCosts(_)),
        Capability::AbilityCostReduction,
    );
    found |= Capabilities::when(
        matches!(rule.what, Governed::AlternativeCost { .. }),
        Capability::AlternativeCostRule,
    ) | Capabilities::when(
        crate::rule_changes::RuleKind::of(rule)
            == Ok(crate::rule_changes::RuleKind::CantActivateMana),
        Capability::ManaLocks,
    );
    found |= Capabilities::when(
        matches!(
            rule.what,
            Governed::PlayLandsFrom(vellum_card::Zone::Library) | Governed::CastFromLibraryTop(_)
        ) || matches!(rule.what, Governed::Player(changes)
            if changes.contains(PlayerRules::LOOK_AT_TOP_OF_LIBRARY)),
        Capability::LibraryTop,
    );
    if let Governed::Player(changes) = rule.what {
        found |=
            Capabilities::when(
                changes.contains(PlayerRules::ONE_DRAW_EACH_TURN),
                Capability::CardsDrawn,
            ) | Capabilities::when(!changes.hexproof_colors().is_empty(), Capability::Hexproof);
    }
    found
}

pub(super) fn is_counter_payment(part: &CostPart) -> bool {
    matches!(part, CostPart::PayCounters(..))
}
