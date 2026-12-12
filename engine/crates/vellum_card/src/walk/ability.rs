//! Walking an [`Ability`] and the cost and continuous-effect parts it holds.

use crate::ability::{Ability, Behavior};
use crate::continuous::{AbilitySources, Governed, LayerSpec, Modification, Replaced, Rewrite};
use crate::cost::{Cost, CostAction, CostPart};
use crate::counter::CounterKind;
use crate::filter::Filter;
use crate::trigger::Subject;

use super::{Node, Visit};

/// Which of an ability's filters a question asks with: the place of the first filter equal to
/// it among those [`Ability::filters`] meets. Stored one-based in a [`NonZeroU8`] so
/// `Option<FilterIx>` fits in one byte on a decision, where the filter itself would not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FilterIx(core::num::NonZeroU8);

impl Ability {
    /// The place of `filter` among the ability's filters, if the ability has it and it says
    /// more than "a card" ([`Filter::Any`]).
    pub fn filter_index(&self, filter: Filter) -> Option<FilterIx> {
        if filter == Filter::Any {
            return None;
        }
        let (mut at, mut found) = (0u8, None);
        self.filters(&mut |each| {
            if found.is_none()
                && *each == filter
                && let Some(one_based) = at.checked_add(1).and_then(core::num::NonZeroU8::new)
            {
                found = Some(FilterIx(one_based));
            }
            at = at.saturating_add(1);
        });
        found
    }

    /// The filter at `ix` among the ability's filters ([`Ability::filter_index`]).
    pub fn filter_at(&self, ix: FilterIx) -> Option<Filter> {
        let target = ix.0.get() - 1;
        let (mut at, mut found) = (0u8, None);
        self.filters(&mut |each| {
            if at == target && found.is_none() {
                found = Some(*each);
            }
            at = at.saturating_add(1);
        });
        found
    }

    /// Calls `visit` with every filter of the ability ([`Ability::walk`]).
    pub fn filters(&self, visit: &mut dyn FnMut(&Filter)) {
        self.walk(&mut |node| {
            if let Node::Filter(filter) = node {
                visit(filter);
            }
        });
    }

    /// Calls `visit` with every filter, amount and condition of the ability: what it may
    /// target, what pays its cost, what triggers it, what it needs to be activated, its
    /// conditions, its continuous effect, what it replaces, the rule change it names, the
    /// amounts of what a mana ability makes and its effect data. A Rust body holds none
    /// anything can read.
    #[allow(clippy::too_many_lines)]
    pub fn walk(&self, visit: Visit) {
        for spec in self.targets() {
            spec.filter.walk(visit);
        }
        if let Some(amount) = self.cost_reduction() {
            amount.walk(visit);
        }
        for part in self.cost().parts() {
            part.walk(visit);
        }
        // What a mana ability makes: an amount a term counts, or a filter whose kinds it reads.
        for term in self.product() {
            if let crate::mana::Kinds::CouldProduce(filter) = term.kinds {
                filter.walk(visit);
            }
            term.amount.walk(visit);
        }
        if let Some(trigger) = self.trigger() {
            if let Subject::A(filter) | Subject::Another(filter) | Subject::ThisOr(filter) =
                &trigger.subject
            {
                filter.walk(visit);
            }
            trigger.whose.walk(visit);
        }
        if let Some(condition) = self.condition() {
            condition.walk(visit);
        }
        if let Some(layer) = self.layer() {
            layer.walk(visit);
        }
        if let Some(change) = self.changes_mana() {
            match change {
                crate::continuous::ManaChange::Adds {
                    tapped:
                        crate::continuous::Tapped::A(filter) | crate::continuous::Tapped::Your(filter),
                    ..
                }
                | crate::continuous::ManaChange::Multiplies { tapped: filter, .. }
                | crate::continuous::ManaChange::ReplaceIfAtLeast { tapped: filter, .. } => {
                    filter.walk(visit);
                }
                crate::continuous::ManaChange::Adds {
                    tapped: crate::continuous::Tapped::AttachedTo,
                    ..
                } => {}
            }
        }
        match self.replacement().map(|r| &r.replaces) {
            Some(
                Replaced::Draw(players, _)
                | Replaced::DrawOfAny(players)
                | Replaced::DamageTo(players)
                | Replaced::Tokens { players },
            ) => {
                players.walk(visit);
            }
            Some(
                Replaced::PutInto(filter, _)
                | Replaced::Enters {
                    objects: filter, ..
                }
                | Replaced::Counters {
                    objects: filter, ..
                },
            ) => {
                filter.walk(visit);
            }
            Some(
                Replaced::None
                | Replaced::ThisEnters
                | Replaced::BeginTurn
                | Replaced::Damage
                | Replaced::Discarded
                | Replaced::ThisPutInto(_),
            )
            | None => {}
        }
        if let Some(replacement) = self.replacement() {
            match &replacement.rewrite {
                Rewrite::EntersWithCounters(kind, amount) => {
                    visit(Node::PlacedCounter(*kind));
                    amount.walk(visit);
                }
                Rewrite::EnterAsCopy { of, .. } => of.walk(visit),
                Rewrite::Devour { filter, .. } => {
                    visit(Node::PlacedCounter(CounterKind::PlusOne));
                    filter.walk(visit);
                }
                Rewrite::Sunburst => {
                    visit(Node::PlacedCounter(CounterKind::PlusOne));
                    visit(Node::PlacedCounter(CounterKind::Charge));
                }
                Rewrite::None
                | Rewrite::ToZone(_)
                | Rewrite::ToZoneWithCounter(..)
                | Rewrite::EntersTapped
                | Rewrite::EntersTappedUnlessFewLands(_)
                | Rewrite::EntersTappedUnlessYouControl(..)
                | Rewrite::EntersUnless { .. }
                | Rewrite::EntersTappedUnlessPayLife(_)
                | Rewrite::MaySkipTurnToUntap
                | Rewrite::Instead
                | Rewrite::Dredge(_)
                | Rewrite::Choose(..)
                | Rewrite::Multiply(_)
                | Rewrite::Plus(_)
                | Rewrite::EntersPrepared
                | Rewrite::Madness
                | Rewrite::PreventAll
                | Rewrite::RevealAndShuffleIntoLibrary => {}
            }
        }
        let Ok(()) = self.try_for_each_rule(|rule| {
            rule.walk(visit);
            Ok::<(), core::convert::Infallible>(())
        });
        if let Some(filter) = &self.only_if_you_control() {
            filter.walk(visit);
        }
        if let Some(restriction) = self.spend() {
            restriction.cast.walk(visit);
            if let Some(abilities) = restriction.abilities {
                abilities.walk(visit);
            }
            if let Some(rider) = restriction.rider {
                rider.players.walk(visit);
            }
        }
        if let Behavior::Data(effect) = self.body() {
            effect.walk(visit);
        }
        if let Some(modal) = self.modes() {
            if let Some(extra) = modal.extra {
                extra.condition.walk(visit);
            }
            for mode in modal.modes {
                for spec in mode.targets {
                    spec.filter.walk(visit);
                }
                mode.effect.walk(visit);
            }
        }
    }
}

impl CostPart {
    pub(super) fn walk(&self, visit: Visit) {
        match self {
            CostPart::This(CostAction::PutCounters(kind, _)) => visit(Node::PlacedCounter(*kind)),
            CostPart::This(_)
            | CostPart::Loyalty(_)
            | CostPart::Life(_)
            | CostPart::PayCounters(..)
            | CostPart::DiscardHand => {}
            CostPart::Chosen(action, chosen) => {
                if let CostAction::PutCounters(kind, _) = action {
                    visit(Node::PlacedCounter(*kind));
                }
                chosen.filter.walk(visit);
            }
            CostPart::Materials(chosen) => chosen.filter.walk(visit),
            CostPart::OneOf(costs) => {
                for part in costs.iter().flat_map(Cost::parts) {
                    part.walk(visit);
                }
            }
        }
    }
}

impl LayerSpec {
    fn walk(&self, visit: Visit) {
        self.affected.walk(visit);
        if let Some(condition) = &self.condition {
            condition.walk(visit);
        }
        for modification in self.modifications {
            modification.walk(visit);
        }
    }
}

impl Modification {
    pub(super) fn walk(&self, visit: Visit) {
        if let Some((power, toughness)) = self.pt_amounts() {
            power.walk(visit);
            if let Some(toughness) = toughness {
                toughness.walk(visit);
            }
        }
    }
}

impl crate::RuleChange {
    fn walk(&self, visit: Visit) {
        self.players.walk(visit);
        match &self.what {
            Governed::SpellCosts { spells, change } => {
                spells.walk(visit);
                if let crate::SpellCost::LessBy(amount) | crate::SpellCost::MoreBy(amount) = change
                {
                    amount.walk(visit);
                }
            }
            Governed::CastSpells(filter)
            | Governed::CastFromLibraryTop(filter)
            | Governed::CastFromZone { spells: filter, .. }
            | Governed::EnterFromZone {
                objects: filter, ..
            }
            | Governed::SpellCap { spells: filter, .. }
            | Governed::SpendAsAnyColor(filter)
            | Governed::AlternativeCost { spells: filter, .. } => {
                filter.walk(visit);
            }
            Governed::ActivateLoyaltyAbilities(objects)
            | Governed::Block(objects)
            | Governed::UntapInUntapStep(objects)
            | Governed::BlockAnyNumber(objects)
            | Governed::Counter(objects)
            | Governed::MustBlock(objects)
            | Governed::MustBeBlocked(objects)
            | Governed::BeBlocked(objects)
            | Governed::NotBlockedByGreaterPower(objects)
            | Governed::BlockedByAtLeast {
                attackers: objects, ..
            }
            | Governed::MustAttack(objects)
            | Governed::AttacksPlayerIfAble(objects)
            | Governed::Alone {
                creatures: objects, ..
            } => {
                objects.walk(visit);
            }
            Governed::BlocksOnly {
                blockers,
                attackers,
            } => {
                blockers.walk(visit);
                attackers.walk(visit);
            }
            Governed::Attack {
                attackers,
                unless_defender_controls,
            } => {
                attackers.walk(visit);
                if let Some(filter) = unless_defender_controls {
                    filter.walk(visit);
                }
            }
            Governed::ActivateAbilities {
                sources: AbilitySources::Matching(filter),
                ..
            }
            | Governed::AbilityCosts(crate::AbilityCost {
                sources: AbilitySources::Matching(filter),
                ..
            }) => filter.walk(visit),
            Governed::ActivateAbilities {
                sources: AbilitySources::Named(_) | AbilitySources::AttachedTo | AbilitySources::Any,
                ..
            }
            | Governed::AbilityCosts(crate::AbilityCost {
                sources: AbilitySources::Named(_) | AbilitySources::AttachedTo | AbilitySources::Any,
                ..
            })
            | Governed::CastNamed(_)
            | Governed::Player(_)
            | Governed::PreventDamage
            | Governed::TakeStep(_)
            | Governed::Goaded
            | Governed::CombatLimit { .. }
            | Governed::AttackCost(_)
            | Governed::ExtraLandPlays(_)
            | Governed::PlayLandsFrom(_) => {}
        }
    }
}
