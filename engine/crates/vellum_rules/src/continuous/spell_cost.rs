//! Spell-cost rule changes (see [CR 601.2f]): per-decision cache and fallback scan.
//!
//! Implements: none. Computes spell-cost modifications from rule changes.
//!
//! [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f

use vellum_card::mana::SymbolCount;
use vellum_card::{Amount, Face, Filter, Governed, ManaCost, Players, SpellCost, Zone};
use vellum_kernel::layout::Layout;
use vellum_kernel::layout::UnsignedNumber as _;
use vellum_kernel::rule_changes::{RuleId, RuleKind, Rules};
use vellum_kernel::trackers::Count;

use super::rule_change::{accepts, in_a_scene, maker_of, merged_rules};
use crate::filter;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::interpret;
use crate::state::State;
use crate::table::{Capability, GameTable};

/// `cost`, the total cost of the spell `face` would be before the rule changes in force
/// ([`crate::cast`]'s `spell_cost`), as those that change what casting it costs `player`
/// leave it, as "Noncreature spells cost {1} more to cast." does. `spell` is the card being
/// cast, "this" of its own abilities. While the game's cards make no such change, one test
/// and `cost` as it was.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn spell_cost<L: Layout, S: SymbolCount>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    spell: L::Slot,
    face: &Face,
    x: u64,
    cost: ManaCost<u64, S>,
) -> Result<ManaCost<u64, S>, Full> {
    let of_kind = t.rules_of(RuleKind::SpellCost);
    if of_kind.is_empty() {
        return Ok(cost);
    }
    changed_cost(s, t, of_kind, player, spell, face, x, cost)
}

/// Active spell-cost rule changes for one player in one state, cached once per decision.
pub(crate) struct SpellCosts<L: Layout> {
    any: (u64, u64, u8),
    active: [Option<(RuleId, L::Slot)>; 8],
    len: u8,
    overflow: bool,
}

impl<L: Layout> SpellCosts<L> {
    /// Scans the battlefield once for active [`RuleKind::SpellCost`] rules affecting `player`.
    #[cold]
    #[inline(never)]
    pub(crate) fn of(s: &State<L>, t: &GameTable, player: Seat) -> Self {
        let rules = t.rules_of(RuleKind::SpellCost);
        let (mut any, mut active, mut len) = ((0u64, 0u64, 0u8), [None; 8], 0usize);
        if rules.is_empty() || first_spell_has_no_tax(s, t, player, rules) {
            return SpellCosts {
                any,
                active,
                len: 0,
                overflow: false,
            };
        }
        let mut spells_cast = None;
        let (merges, lost) = (t.can(Capability::Merges), s.any_abilities_lost());
        for (slot, d) in s.permanents_with_derived() {
            let mut own = s.definition(slot).rules(t);
            if merges {
                own = own.union(merged_rules(s, t, slot));
            }
            for id in own.common(rules).iter() {
                let rule = t.rule(id);
                if !filter::is_for(&rule.players, player, d.controller)
                    || !cost_rule_holds(s, t, slot, id, lost)
                {
                    continue;
                }
                let Governed::SpellCosts { spells, change } = rule.what else {
                    unreachable!("a rule change about what a spell costs");
                };
                if spells == Filter::Any
                    && matches!(change, SpellCost::MoreBy(&Amount::SpellsCast(Players::You)))
                {
                    // See CR 601.2f and see CR 601.2i: the new spell has yet to become cast.
                    any.0 += *spells_cast.get_or_insert_with(|| {
                        u64::from(s.counted(Count::SpellsCast, player).to_u32_saturating())
                    });
                    continue;
                }
                if len == active.len() {
                    return SpellCosts {
                        any,
                        active,
                        len: 0,
                        overflow: true,
                    };
                }
                // Other dynamic amounts still need the permanent that makes the rule.
                if matches!(spells, Filter::Any)
                    && !matches!(change, SpellCost::LessBy(_) | SpellCost::MoreBy(_))
                {
                    add_cost_change(change, 0, &mut any.0, &mut any.1, &mut any.2);
                } else {
                    active[len] = Some((id, slot));
                    len += 1;
                }
            }
        }
        SpellCosts {
            any,
            active,
            len: u8::try_from(len).expect("at most 8 active spell-cost rules"),
            overflow: false,
        }
    }

    /// The last X where a mana-value filter can make the cost drop.
    pub(crate) fn last_x_cost_drop(&self, t: &GameTable, face: &Face) -> Option<u64> {
        if face.cost.x == 0 {
            return None;
        }
        let drop_at = |rule: &vellum_card::RuleChange| {
            let Governed::SpellCosts { spells, change } = rule.what else {
                return None;
            };
            last_drop_in_filter(spells, spells, face, change)
        };
        let external = if self.overflow {
            t.rules_of(RuleKind::SpellCost)
                .iter()
                .filter_map(|id| drop_at(t.rule(id)))
                .max()
        } else {
            self.active[..usize::from(self.len)]
                .iter()
                .flatten()
                .filter_map(|&(id, _)| drop_at(t.rule(id)))
                .max()
        };
        let own = face
            .abilities
            .iter()
            .filter(|ability| ability.zones().contains(Zone::Stack))
            .filter_map(|ability| ability.rule().and_then(drop_at))
            .max();
        external.max(own)
    }

    /// [`spell_cost`], with the rules this found for the player. `spell` is the card being cast.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply(
        &self,
        s: &State<L>,
        t: &GameTable,
        player: Seat,
        spell: L::Slot,
        face: &Face,
        x: u64,
        cost: ManaCost<u64>,
    ) -> Result<ManaCost<u64>, Full> {
        if self.overflow {
            let rules = t.rules_of(RuleKind::SpellCost);
            return changed_cost(s, t, rules, player, spell, face, x, cost);
        }
        let (mut more, mut less, mut floor) = self.any;
        let own = t.can(Capability::SelfCostReduction);
        if self.len == 0 && (more | less | u64::from(floor)) == 0 && !own {
            return Ok(cost);
        }
        if own {
            own_changes(
                s, t, player, spell, face, x, &mut more, &mut less, &mut floor,
            )?;
        }
        for (id, source) in self.active[..usize::from(self.len)].iter().flatten() {
            let Governed::SpellCosts { spells, change } = t.rule(*id).what else {
                unreachable!("a rule change about what a spell costs");
            };
            let applies = if spells == Filter::HasChosenName {
                has_chosen_name(s, t, *source, spell, face)
            } else {
                accepts(spells, face, x)
            };
            if applies {
                let by = match change {
                    SpellCost::LessBy(_) | SpellCost::MoreBy(_) => {
                        count_of(s, t, *source, s.derived(*source).controller, player, change)?
                    }
                    SpellCost::More(_) | SpellCost::Less(_) | SpellCost::AtLeast(_) => 0,
                };
                add_cost_change(change, by, &mut more, &mut less, &mut floor);
            }
        }
        Ok(apply_cost_changes(cost, more, less, floor))
    }
}

/// A composed mana-value predicate can change only at one of its leaf thresholds.
fn last_drop_in_filter(
    filter: Filter,
    whole: Filter,
    face: &Face,
    change: SpellCost,
) -> Option<u64> {
    match filter {
        Filter::ManaValueAtMost(n) => {
            let remaining = u64::from(n).checked_sub(face.cost.total(0))?;
            let x = remaining / u64::from(face.cost.x) + 1;
            let before = accepts(whole, face, x - 1);
            let after = accepts(whole, face, x);
            match change {
                SpellCost::Less(_) | SpellCost::LessBy(_) => (!before && after).then_some(x),
                SpellCost::More(_) | SpellCost::MoreBy(_) | SpellCost::AtLeast(_) => {
                    (before && !after).then_some(x)
                }
            }
        }
        Filter::Not(inner) => last_drop_in_filter(*inner, whole, face, change),
        Filter::All(filters) | Filter::AnyOf(filters) => filters
            .iter()
            .filter_map(|&inner| last_drop_in_filter(inner, whole, face, change))
            .max(),
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::Keywords(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::ManaCostIs(_)
        | Filter::InZone(_)
        | Filter::Attacking
        | Filter::Unblocked => None,
    }
}

/// Checks the name of the spell face being cast. Before casting, that face may differ
/// from the one the card has in its current zone (see [CR 709.3b]): "While on the stack,
/// only the characteristics of the half being cast exist." A fused spell has both halves' names
/// (see [CR 709.4a]): "An object has the chosen name if one of its names is the chosen name."
/// When showing the cost of a card in hand, check the face whose cost is displayed.
///
/// [CR 709.3b]: https://yawgatog.com/resources/magic-rules/#R7093b
/// [CR 709.4a]: https://yawgatog.com/resources/magic-rules/#R7094a
#[cold]
#[inline(never)]
fn has_chosen_name<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    source: L::Slot,
    spell: L::Slot,
    face: &Face,
) -> bool {
    s.chosen(source)
        .and_then(|chosen| chosen.card_name(t))
        .is_some_and(|name| {
            if s.object(spell).zone() == Zone::Stack {
                s.has_name(t, spell, name)
            } else {
                s.copiable(spell).has_name_as_spell(t, face, name)
            }
        })
}

/// Adds a change to the totals of increases, reductions and the greatest floor. `by` is the
/// evaluated dynamic amount, found by the caller.
#[inline]
fn add_cost_change(change: SpellCost, by: u32, more: &mut u64, less: &mut u64, floor: &mut u8) {
    // At most one byte per rule per permanent, of which the slot pool has at most 512, and
    // a count of at most `u32::MAX` for each.
    match change {
        SpellCost::More(n) => *more += u64::from(n),
        SpellCost::MoreBy(_) => *more += u64::from(by),
        SpellCost::Less(n) => *less += u64::from(n),
        SpellCost::LessBy(_) => *less += u64::from(by),
        SpellCost::AtLeast(n) => *floor = (*floor).max(n),
    }
}

/// The dynamic amount, with the object in `slot` as "this". A reduction reads the source's
/// controller as "you", and a tax reads the spell's caster.
#[inline]
fn count_of<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    controller: Seat,
    caster: Seat,
    change: SpellCost,
) -> Result<u32, Full> {
    match change {
        SpellCost::LessBy(amount) => interpret::amount_for(s, t, slot, controller, *amount),
        SpellCost::MoreBy(&Amount::SpellsCast(Players::You)) => {
            Ok(s.counted(Count::SpellsCast, caster).to_u32_saturating())
        }
        SpellCost::MoreBy(amount) => interpret::amount_for(s, t, slot, caster, *amount),
        SpellCost::More(_) | SpellCost::Less(_) | SpellCost::AtLeast(_) => Ok(0),
    }
}

/// Adds the changes the spell's own static abilities make to what it costs, as affinity does
/// (see [CR 702.41a]): "Affinity is a static ability that functions while the spell with
/// affinity is on the stack." The spell is on the stack as its cost is determined (see
/// [CR 601.2a]): "a player first moves that card (or that copy of a card) from where it is to
/// the stack." A check of whether it could be cast reads them of the card where it is, as it
/// would be read there. They count as the cost is determined and are locked in with it (see
/// [CR 601.2f]): "Then the resulting total cost becomes “locked in.” If effects would change
/// the total cost after this time, they have no effect."
///
/// [CR 702.41a]: https://yawgatog.com/resources/magic-rules/#R70241a
/// [CR 601.2a]: https://yawgatog.com/resources/magic-rules/#R6012a
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn own_changes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    spell: L::Slot,
    face: &Face,
    x: u64,
    more: &mut u64,
    less: &mut u64,
    floor: &mut u8,
) -> Result<(), Full> {
    for ability in face.abilities {
        let Some(rule) = ability.rule() else {
            continue;
        };
        let Governed::SpellCosts { spells, change } = rule.what else {
            continue;
        };
        if !ability.zones().contains(Zone::Stack)
            || !filter::is_for(&rule.players, player, player)
            || !accepts(spells, face, x)
            || !interpret::condition_holds_for(s, t, spell, player, ability)
        {
            continue;
        }
        #[cfg(debug_assertions)]
        crate::coverage::hit(ability);
        let by = count_of(s, t, spell, player, player, change)?;
        add_cost_change(change, by, more, less, floor);
    }
    Ok(())
}

#[inline]
fn apply_cost_changes<S: SymbolCount>(
    mut cost: ManaCost<u64, S>,
    more: u64,
    less: u64,
    floor: u8,
) -> ManaCost<u64, S> {
    // Generic cost floors at zero. The minimum applies after all increases and reductions.
    let floor = u64::from(floor).saturating_sub(cost.payment_symbols());
    cost.generic = (cost.generic + more).saturating_sub(less).max(floor);
    cost
}

#[inline]
fn cost_rule_holds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    id: RuleId,
    lost: bool,
) -> bool {
    let holds = if !lost {
        t.rule_condition(id).is_none_or(|c| {
            interpret::without_a_scene(s, slot, c).unwrap_or_else(|| in_a_scene(s, t, slot, id))
        })
    } else if let Some((index, ability)) = maker_of(s, t, slot, id) {
        ability.condition().is_none_or(|c| {
            interpret::without_a_scene(s, slot, c)
                .unwrap_or_else(|| interpret::static_condition_holds(s, t, slot, index, ability))
        })
    } else {
        return false;
    };
    #[cfg(debug_assertions)]
    if holds && let Some((_, ability)) = maker_of(s, t, slot, id) {
        crate::coverage::hit(ability);
    }
    holds
}

/// A tax for earlier spells adds zero to the caster's first spell; no source of that tax
/// needs to be inspected when it is the only kind of spell cost rule in the table.
#[inline]
fn first_spell_has_no_tax<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    rules: Rules,
) -> bool {
    rules == t.rules_of(RuleKind::SpellCountTax)
        && s.counted(Count::SpellsCast, player).to_u32_saturating() == 0
}

/// [`spell_cost`] while the game's cards make a change of what a spell costs: each
/// permanent whose static ability makes one of `rules` for `player`, whose condition holds
/// and whose filter accepts the spell changes it. "Each opponent" and "you" are read for
/// the permanent's controller (see [CR 109.5]): "For a static ability, this is the current
/// controller of the object it's on." Casting applies these changes in order (see [CR 601.2f]):
/// "The total cost is the mana cost or alternative cost (as determined in rule 601.2b), plus all
/// additional costs and cost increases, and minus all cost reductions. If multiple cost
/// reductions apply, the player may apply them in any order. If the mana component of the
/// total cost is reduced to nothing by cost reduction effects, it is considered to be {0}.
/// It can't be reduced to less than {0}." Then the greatest floor: "Once the total cost is
/// determined, any effects that directly affect the total cost are applied." A reduction leaves
/// colored and hybrid symbols as they are (see [CR 118.7a]): "Effects that reduce a cost by an
/// amount of generic mana affect only the generic mana component of that cost. They can't affect
/// the colored or colorless mana components of that cost."
///
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
/// [CR 118.7a]: https://yawgatog.com/resources/magic-rules/#R1187a
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn changed_cost<L: Layout, S: SymbolCount>(
    s: &State<L>,
    t: &GameTable,
    rules: Rules,
    player: Seat,
    spell: L::Slot,
    face: &Face,
    x: u64,
    cost: ManaCost<u64, S>,
) -> Result<ManaCost<u64, S>, Full> {
    let (mut more, mut less, mut floor) = (0u64, 0u64, 0u8);
    if t.can(Capability::SelfCostReduction) {
        own_changes(
            s, t, player, spell, face, x, &mut more, &mut less, &mut floor,
        )?;
    }
    if first_spell_has_no_tax(s, t, player, rules) {
        return Ok(apply_cost_changes(cost, more, less, floor));
    }
    let mut matching = Rules::NONE;
    for id in rules.iter() {
        let Governed::SpellCosts { spells, .. } = t.rule(id).what else {
            unreachable!("a rule change about what a spell costs");
        };
        if spells == Filter::HasChosenName || accepts(spells, face, x) {
            matching = matching.with(id);
        }
    }
    if matching.is_empty() {
        return Ok(apply_cost_changes(cost, more, less, floor));
    }
    let merges = t.can(Capability::Merges);
    let lost = s.any_abilities_lost();
    for (slot, d) in s.permanents_with_derived() {
        let mut own = s.definition(slot).rules(t);
        if merges {
            own = own.union(merged_rules(s, t, slot));
        }
        for id in own.common(matching).iter() {
            let rule = t.rule(id);
            let Governed::SpellCosts { spells, change } = rule.what else {
                unreachable!("a rule change about what a spell costs");
            };
            if filter::is_for(&rule.players, player, d.controller)
                && (spells != Filter::HasChosenName || has_chosen_name(s, t, slot, spell, face))
                && cost_rule_holds(s, t, slot, id, lost)
            {
                let by = count_of(s, t, slot, d.controller, player, change)?;
                add_cost_change(change, by, &mut more, &mut less, &mut floor);
            }
        }
    }
    Ok(apply_cost_changes(cost, more, less, floor))
}
