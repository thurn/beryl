//! Mana payment for an activation when the game can grant a spending permission.
//!
//! Implements: CR 609.4b

use vellum_card::mana::{HybridCounts as _, SymbolCount};
use vellum_kernel::Number as _;
use vellum_kernel::UnsignedNumber as _;
use vellum_kernel::layout::PaymentCost;

use crate::bitboard::Bitboard;
use crate::card::{Ability, Chosen, Cost, CostAction, ManaColor, ManaCost, Measure, Words};
use crate::continuous::rule_change;
use crate::decision::{OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::mana::{self, Funds, Paying, Plans};
use crate::replacement::event::Sink;
use crate::state::{ObjectRef, RuleKind, StackEntry, StackItem, State};
use crate::table::{Capability, GameTable};

use super::costs::spent_by_entry;
use super::outlets::{self, simulate};
use super::parts;

/// The ability's source and the permanent reserved for an ordinary part of its cost.
pub(super) struct ActivationPayment<L: Layout> {
    pub source: ObjectRef<L>,
    pub player: Seat,
    pub exclude: Bitboard<L::Slot>,
    needs_source: bool,
    sacrifice: Option<(&'static Chosen, Words)>,
}

impl<L: Layout> ActivationPayment<L> {
    #[allow(
        clippy::inline_always,
        reason = "Callgrind counted more than 100,000 instructions when the rollout called this guard out of line"
    )]
    #[inline(always)]
    pub(super) fn of_entry(
        s: &State<L>,
        t: &GameTable,
        entry: &StackEntry<L>,
        cost: PaymentCost<L>,
    ) -> Option<Self> {
        let StackItem::Activated { of, .. } = entry.item else {
            return None;
        };
        if !needs_planner(t) {
            return None;
        }
        Self::for_entry(s, t, entry, of.source?, cost)
    }

    #[cold]
    #[inline(never)]
    fn for_entry(
        s: &State<L>,
        t: &GameTable,
        entry: &StackEntry<L>,
        source: ObjectRef<L>,
        cost: PaymentCost<L>,
    ) -> Option<Self> {
        let ability = entry.ability_in(t)?;
        let sacrifice = ability.cost().chosen_sacrifice();
        if sacrifice.is_none() && (!has_rule(t) || !has_colored_symbols(cost)) {
            return None;
        }
        Some(Self::new(
            source,
            entry.controller(),
            spent_by_entry(s, t, entry),
            ability,
            s.entry_words(entry),
        ))
    }

    pub(super) fn new(
        source: ObjectRef<L>,
        player: Seat,
        exclude: Bitboard<L::Slot>,
        ability: &Ability,
        words: Words,
    ) -> Self {
        let cost = ability.cost();
        let sacrifice = cost.chosen_sacrifice().map(|chosen| (chosen, words));
        Self {
            source,
            player,
            exclude,
            needs_source: needs_source(cost) || (sacrifice.is_some() && cost.does(CostAction::Tap)),
            sacrifice,
        }
    }

    fn paying(&self, s: &State<L>, t: &GameTable) -> Paying<L> {
        if self.sacrifice.is_some() {
            Paying::activating(s, t, self.source.slot)
        } else {
            Paying::NOTHING
        }
    }

    /// Cost matching follows [CR 609.4b]: "this affects only how the player may pay a cost. It doesn't change
    /// that cost, and it doesn't change what mana was actually spent to pay that cost."
    ///
    /// See [CR 611.3b]: "The effect applies at all times that the permanent generating it is
    /// on the battlefield" and see [CR 601.2g]: "Mana abilities must be activated before costs
    /// are paid." An outlet's sacrifice can therefore end the permission before spending.
    ///
    /// [CR 609.4b]: https://yawgatog.com/resources/magic-rules/#R6094b
    /// [CR 611.3b]: https://yawgatog.com/resources/magic-rules/#R6113b
    /// [CR 601.2g]: https://yawgatog.com/resources/magic-rules/#R6012g
    fn permits(&self, s: &State<L>, t: &GameTable) -> bool {
        s.permanent(self.source).is_some()
            && rule_change::spends_as_any_color(s, t, self.player, self.source.slot)
    }

    fn matching_cost(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: PaymentCost<L>,
    ) -> Result<PaymentCost<L>, Full> {
        if !self.permits(s, t) {
            return Ok(cost);
        }
        let colored = i64::try_from(cost.payment_symbols() - cost.symbols[5].to_u64())
            .map_err(|_| Full::here())?;
        let generic = cost
            .generic
            .to_i64()
            .checked_add(colored)
            .and_then(L::Mana::try_from_i64)
            .ok_or_else(Full::here)?;
        let mut symbols = [L::Mana::ZERO; 6];
        symbols[5] = cost.symbols[5];
        Ok(ManaCost {
            generic,
            symbols,
            hybrid: Default::default(),
            x: cost.x,
        })
    }

    #[cold]
    #[inline(never)]
    pub(super) fn plans(
        &self,
        s: &State<L>,
        t: &GameTable,
        sink: &mut Sink<L>,
        cost: &mut PaymentCost<L>,
        greedy: bool,
    ) -> Result<Plans<L>, Full> {
        let printed = *cost;
        let matched = self.matching_cost(s, t, printed)?;
        let plans = self.plans_matching(s, t, sink, printed, matched, greedy)?;
        if matched == printed || !plans.is_empty() {
            *cost = matched;
            return Ok(plans);
        }
        // A source that ends the permission might have been assigned an off-color by the
        // relaxed matcher. Give it a chance to produce the printed color.
        self.plans_matching(s, t, sink, printed, printed, greedy)
    }

    fn plans_matching(
        &self,
        s: &State<L>,
        t: &GameTable,
        sink: &mut Sink<L>,
        cost: PaymentCost<L>,
        matched: PaymentCost<L>,
        greedy: bool,
    ) -> Result<Plans<L>, Full> {
        let paying = self.paying(s, t);
        if matched == cost && !self.needs_source && self.sacrifice.is_none() {
            return mana::plans(s, t, sink, self.player, cost, self.exclude, greedy, paying);
        }
        // A plan that only taps permanents and spends mana leaves the other costs as payable as
        // they are now, when what they choose reads nothing tapping changes: ask once, without
        // copying the state for each plan. Then two plans that sacrifice, exile or pay life for
        // the same sources leave them equally payable too, however many lands each taps: ask
        // once for each.
        let taps_alone = matched == cost && self.taps_keep_other_costs();
        let mut before = None;
        let mut by_changes = mana::ByChanges::new();
        mana::plans_accepting::<L, false, true>(
            s,
            t,
            sink,
            self.player,
            matched,
            self.exclude,
            greedy,
            paying,
            |sources, plan| {
                if taps_alone && sources.only_taps(plan) {
                    return Ok(*before.get_or_insert_with(|| self.other_costs_available(s, t)));
                }
                let check = || {
                    let mut spent = [L::Mana::ZERO; 6];
                    let after = simulate(s, t, |after, sink| {
                        spent = mana::pay_from_sources(
                            after,
                            t,
                            sink,
                            self.player,
                            matched,
                            sources,
                            plan,
                            paying,
                        )?;
                        Ok(())
                    })?;
                    Ok(self.other_costs_available(&after, t)
                        && (matched == cost
                            || self.permits(&after, t)
                            || mana::amounts_pay(spent, cost)))
                };
                if taps_alone {
                    by_changes.answer(sources, plan, check)
                } else {
                    check()
                }
            },
        )
    }

    /// Whether tapping permanents for mana cannot change whether the costs other than mana can
    /// be paid: the source stays, and a sacrifice counts permanents by a filter that reads
    /// neither whether they are tapped nor their power or toughness.
    fn taps_keep_other_costs(&self) -> bool {
        self.sacrifice.is_none_or(|(chosen, _)| {
            matches!(chosen.measure, Measure::Count(_)) && !chosen.filter.reads_tapped_or_size()
        })
    }

    fn other_costs_available(&self, s: &State<L>, t: &GameTable) -> bool {
        (!self.needs_source || s.permanent(self.source).is_some())
            && self.sacrifice.is_none_or(|(chosen, words)| {
                parts::payable_through(
                    s,
                    t,
                    self.player,
                    self.source.slot,
                    CostAction::Sacrifice,
                    chosen,
                    words,
                )
            })
    }

    #[cold]
    #[inline(never)]
    pub(super) fn payable(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: PaymentCost<L>,
    ) -> Result<bool, Full> {
        if !self.other_costs_available(s, t) {
            return Ok(false);
        }
        let mut matched = cost;
        if !self
            .plans(s, t, &mut Sink::off(), &mut matched, true)?
            .is_empty()
        {
            return Ok(true);
        }
        if !t.can(Capability::PricedMana) {
            return Ok(false);
        }
        let keeps = |after: &State<L>, cost| self.payable(after, t, cost);
        outlets::payable_through(
            s,
            t,
            self.player,
            cost,
            self.exclude,
            self.paying(s, t),
            &keeps,
        )
    }

    /// Reuses the decision's funds for a payment in the printed colors. Reserve the
    /// activation's source if a later part needs it. That payment still works if making
    /// its mana ends the permission to use other colors.
    ///
    /// With no rich sources or source with an alternative sacrifice ability, the funds
    /// also rule out a cost they cannot cover, even with the spending permission applied.
    #[cold]
    #[inline(never)]
    pub(super) fn payable_with_funds(
        &self,
        s: &State<L>,
        t: &GameTable,
        funds: &Funds<L>,
        cost: PaymentCost<L>,
    ) -> bool {
        if self.sacrifice.is_some() {
            return self.payable(s, t, cost).unwrap_or(true);
        }
        let mut reserve = self.exclude;
        if self.needs_source {
            reserve.insert(self.source.slot);
        }
        if funds.pays(s, t, cost, reserve) {
            return true;
        }
        if !t.can_either(Capability::PricedMana, Capability::ManaChanges)
            && !t.can(Capability::SacrificeAlternative)
            && let Ok(matched) = self.matching_cost(s, t, cost)
            && ((!self.needs_source && matched == cost) || !funds.pays(s, t, matched, self.exclude))
        {
            return false;
        }
        self.payable(s, t, cost).unwrap_or(true)
    }

    /// Ask for mana abilities until a whole payment is possible from the pool. Choosing
    /// a pool unit commits to spending that mana before taking any further actions.
    #[cold]
    #[inline(never)]
    pub(super) fn manual_options(
        &self,
        s: &State<L>,
        t: &GameTable,
        printed: PaymentCost<L>,
        remaining: PaymentCost<L>,
    ) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
        let funding = remaining == printed;
        let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
        let matched = self.manual_cost(s, t, printed, remaining)?;
        let pool = s.player(self.player).mana().amounts();
        for color in ManaColor::ALL {
            let kind = color.index();
            if pool[kind].is_zero() || !mana::helps(matched, kind) {
                continue;
            }
            let mut after = pool;
            after[kind] -= L::Mana::ONE;
            let mut rest = matched;
            mana::pay_unit(&mut rest, kind);
            if mana::amounts_pay(after, rest) {
                out.push(Opt::Pool(color))?;
            }
        }
        if funding {
            self.funding_options(s, t, printed, &mut out)?;
        }
        Ok(out)
    }

    fn funding_options(
        &self,
        s: &State<L>,
        t: &GameTable,
        cost: PaymentCost<L>,
        out: &mut L::Queue<Opt<L>, OPTIONS>,
    ) -> Result<(), Full> {
        let candidates =
            mana::manual_candidates(s, t, self.player, ManaCost::NONE, self.paying(s, t))?;
        for &option in candidates.iter() {
            let (Opt::Mana { slot, .. } | Opt::Activate { slot, .. }) = option else {
                continue;
            };
            if self.exclude.contains(slot) {
                continue;
            }
            let after = simulate(s, t, |after, sink| {
                mana::manual_float(after, t, sink, self.player, option)
            })?;
            if self.payable(&after, t, cost)? {
                out.push(option)?;
            }
        }
        if t.can(Capability::PricedMana) {
            let keeps = |after: &State<L>, cost| self.payable(after, t, cost);
            for outlet in &mana::outlets(s, t, self.player, self.exclude) {
                if !outlets::takes(s, t, outlet, cost, &keeps)?.is_empty() {
                    out.push(Opt::Activate {
                        slot: outlet.slot,
                        ability: outlet.ability,
                    })?;
                }
            }
        }
        Ok(())
    }

    /// Before spending starts the pending amount still has its printed symbols. After spending
    /// one unit, it is the smaller, already matched cost and only pool payments are offered.
    pub(super) fn manual_cost(
        &self,
        s: &State<L>,
        t: &GameTable,
        printed: PaymentCost<L>,
        remaining: PaymentCost<L>,
    ) -> Result<PaymentCost<L>, Full> {
        if printed == remaining {
            self.matching_cost(s, t, printed)
        } else {
            Ok(remaining)
        }
    }
}

#[inline]
pub(super) fn has_rule(t: &GameTable) -> bool {
    !t.rules_of(RuleKind::SpendAsAnyColor).is_empty()
}

pub(super) fn has_colored_symbols(
    cost: ManaCost<impl vellum_kernel::UnsignedNumber, impl SymbolCount>,
) -> bool {
    cost.hybrid.has_pairs()
        || cost.symbols[..5]
            .iter()
            .any(|&n| n != <_ as SymbolCount>::NO_SYMBOLS)
}

#[inline]
pub(super) fn needs_planner(t: &GameTable) -> bool {
    has_rule(t) || t.can(Capability::ActivationSacrifice)
}

/// An ability may need funding first when the objects it sacrifices can produce that mana.
/// Chosen objects that pay a tap cost must still be untapped.
pub(super) fn mana_before_parts(cost: &Cost) -> bool {
    has_colored_symbols(cost.mana)
        && (!cost.chooses() || matches!(cost.measure(), Some(Measure::ForGeneric(_))))
}

/// Removing or changing counters still needs the permanent after the mana is spent.
fn needs_source(cost: &Cost) -> bool {
    mana_before_parts(cost) && (cost.is_loyalty() || cost.removes().is_some())
}
