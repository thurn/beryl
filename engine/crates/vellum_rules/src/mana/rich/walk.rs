//! The choice of plain sources and of extra sources without a price for a rich payment.
//!
//! Implements: none. Enumerates which sources a sequence plan of `mana::rich` taps.

use vellum_card::mana::HybridCounts as _;
use vellum_kernel::{Number as _, UnsignedNumber};

use crate::card::ManaCost;
use crate::fixed::Full;
use crate::layout::Layout;

use super::super::sources::Sources;
use super::super::{CLASSES, KINDS, Taps};
use super::{RichSupply, Step};

/// Extra sources whose mana abilities all lack a price, such as lands under Mana Flare, that
/// make the same mana: each kind of mana one member can make, and for each member, the
/// activation that makes each. Such sources are never branched on in the search for plans:
/// a [`Walk`] chooses how many members a payment taps and for what, as it does for a plain
/// class, because what one makes does not depend on when it is activated. Members are always
/// tapped in order, so that two payments that differ only in which of two such sources they
/// tap are one.
/// `(unrestricted_made, restricted_made, rider)` for one outcome of a [`Free`] source.
type FreeOutcome<M> = ([M; KINDS], [M; KINDS], bool);

pub(super) struct Free<M> {
    /// The extra's index in [`Sources::extras`] and the activation for each of `outcomes`.
    members: Vec<(u8, Vec<usize>)>,
    outcomes: Vec<FreeOutcome<M>>,
    /// The most mana one activation makes.
    most: u64,
    consumed: bool,
}

impl<M: UnsignedNumber> Free<M> {
    pub(super) fn of<L: Layout<Mana = M>>(sources: &Sources<L>) -> Result<Vec<Self>, Full> {
        let mut free: Vec<Self> = Vec::new();
        let mut made_by: Vec<(FreeOutcome<M>, usize)> = Vec::new();
        for (ei, extra) in sources.extras.iter().enumerate() {
            if !is_free(sources, ei) {
                continue;
            }
            made_by.clear();
            extra.each_outcome(|outcome| {
                let act = &extra.activations[outcome.activation];
                let key = (outcome.unrestricted, outcome.restricted, act.rider);
                if !made_by.iter().any(|&(m, _)| m == key) {
                    made_by.push((key, outcome.activation));
                }
            })?;
            made_by.sort_unstable();
            let consumed = extra.activations.iter().any(|a| a.consumed);
            let acts: Vec<usize> = made_by.iter().map(|&(_, a)| a).collect();
            let member = (u8::try_from(ei).expect("fits u8"), acts);
            let outcomes = made_by.iter().map(|&(made, _)| made);
            if let Some(group) = free
                .iter_mut()
                .find(|g| g.consumed == consumed && g.outcomes.iter().copied().eq(outcomes.clone()))
            {
                group.members.push(member);
                continue;
            }
            if extra.most > 0 {
                free.push(Free {
                    members: vec![member],
                    outcomes: outcomes.collect(),
                    most: extra.most,
                    consumed,
                });
            }
        }
        Ok(free)
    }
}

/// Whether every mana ability of extra `ei` of `sources` lacks a price.
pub(super) fn is_free<L: Layout>(sources: &Sources<L>, ei: usize) -> bool {
    sources.extras[ei]
        .activations
        .iter()
        .all(|a| a.price.is_zero())
}

/// What a [`Walk`] has chosen: remembered mana, plain sources, and the members of [`Free`]
/// sources, as the steps that activate them.
pub(super) struct Chosen<L: Layout> {
    pub(super) rem_used: u8,
    pub(super) taps: Taps<L>,
    /// `(class_index, color_index)` for each plain source this payment taps.
    pub(super) plain: Vec<(u8, u8)>,
    pub(super) extra_used: [u8; CLASSES],
    /// The activations of [`Free`] sources this payment makes.
    pub(super) steps: Vec<Step<L::Mana>>,
}

/// The spell or ability's cost and the prices of the mana abilities chosen to pay it.
/// The walk requires every unit of the total and uses the representable symbols to reject
/// choices that cannot pay. The caller still checks each price in activation order.
pub(super) struct WalkCost {
    exact_total: u64,
    minimum_symbols: ManaCost<u32, u64>,
}

impl WalkCost {
    pub(super) fn new(cost: ManaCost<u64, u64>) -> Self {
        Self {
            exact_total: cost.total(0),
            minimum_symbols: cost.map_generic(|_| 0),
        }
    }

    pub(super) fn add_price(&mut self, price: ManaCost) {
        self.exact_total = self.exact_total.saturating_add(price.total(0));
        for (symbol, more) in self.minimum_symbols.symbols.iter_mut().zip(price.symbols) {
            *symbol = symbol.saturating_add(u64::from(more));
        }
        for (pair, count) in price.hybrid.pairs() {
            let index = vellum_card::Hybrid::pair(pair).expect("a hybrid pair");
            let sum = self
                .minimum_symbols
                .hybrid
                .count(index)
                .saturating_add(u64::from(count));
            self.minimum_symbols.hybrid = self
                .minimum_symbols
                .hybrid
                .try_with_count(index, sum)
                .expect("wide symbols fit");
        }
    }
}

/// The ways to choose, beside all of `pool`, the remembered mana, the untapped members of each
/// class and the unused members of each [`Free`] source, and the color or outcome of each, that
/// together make at least the exact total and pay the represented symbols. The caller checks
/// the exact payment and tells the walk whether to keep adding sources.
pub(super) struct Walk<'a, L: Layout> {
    cost: WalkCost,
    pool: [L::Mana; KINDS],
    sources: &'a Sources<L>,
    free: &'a [Free<L::Mana>],
    /// Whether it may tap a class of the larger amount of a source whose mana abilities make
    /// two amounts (`Class::is_alternative`): without, it taps such a source for its smaller.
    tap_alternatives: bool,
}

impl<'a, L: Layout> Walk<'a, L> {
    pub(super) fn new(
        cost: WalkCost,
        pool: [L::Mana; KINDS],
        sources: &'a Sources<L>,
        free: &'a [Free<L::Mana>],
        tap_alternatives: bool,
    ) -> Self {
        Walk {
            cost,
            pool,
            sources,
            free,
            tap_alternatives,
        }
    }

    /// Calls `f` with each choice whose mana pays the cost and the unrestricted pool the
    /// choice produced. Where `f` returns `None`, no order of activations pays, so the walk
    /// goes on adding sources. `Some(false)` ends the walk.
    pub(super) fn each(
        &self,
        extra_used: [u8; CLASSES],
        f: &mut impl FnMut(&Chosen<L>, [L::Mana; KINDS]) -> Option<bool>,
    ) {
        let mut ch = Chosen {
            rem_used: 0,
            taps: crate::layout::Table::filled(0),
            plain: Vec::new(),
            extra_used,
            steps: Vec::new(),
        };
        let pool_sum: u64 = self
            .pool
            .iter()
            .fold(0u64, |a, &n| a.saturating_add(n.to_u64()));
        let mut most = pool_sum + u64::try_from(self.sources.remembered().len()).expect("fits");
        for (i, c) in self.sources.classes().iter().enumerate() {
            most += u64::from(avail_class(self.sources, &ch.taps, i)) * u64::from(c.amount);
        }
        for fr in self.free {
            most += u64::from(self.free_avail(fr, &ch)) * fr.most;
        }
        if most < self.cost.exact_total {
            return;
        }
        self.walk(0, 0, pool_sum, most - pool_sum, true, &mut ch, f);
    }

    fn free_avail(&self, fr: &Free<L::Mana>, ch: &Chosen<L>) -> u8 {
        fr.members
            .iter()
            .map(|&(e, _)| {
                let e = usize::from(e);
                // Unused members; saturating at 0 means none left.
                self.sources.extras[e]
                    .count
                    .saturating_sub(ch.extra_used[e])
            })
            .sum()
    }

    /// Chooses position `pos` onward: the remembered mana, then the classes, then the free
    /// sources. `must` counts the sources chosen, each of which pays at least one unit of the
    /// cost or a price in a payment that needs it. This bounds the number of chosen sources by
    /// the full mana total. `have_max` is the most mana the pool and the chosen sources make.
    /// `remaining` bounds what the pool could gain from the positions still to visit.
    /// `fresh` says the last position chose a source, so `ch` has not been offered to `f`.
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &self,
        pos: usize,
        must: u64,
        have_max: u64,
        remaining: u64,
        fresh: bool,
        ch: &mut Chosen<L>,
        f: &mut impl FnMut(&Chosen<L>, [L::Mana; KINDS]) -> Option<bool>,
    ) -> bool {
        if have_max + remaining < self.cost.exact_total {
            return true;
        }
        let rem_len = self.sources.remembered().len();
        let classes = self.sources.classes();
        let end = rem_len + classes.len() + self.free.len();
        if fresh
            && have_max >= self.cost.exact_total
            && let Some(pool) = self.paying_pool(ch)
        {
            // One more source would be one the payment does not need, unless no order of
            // activations pays with these.
            match f(ch, pool) {
                Some(more) => return more,
                None if pos == end => return true,
                None => {}
            }
        }
        if pos == end || must == self.cost.exact_total {
            return true;
        }
        if pos < rem_len {
            let bit = 1u8 << pos;
            ch.rem_used |= bit;
            let remaining = remaining - 1;
            let more = self.walk(pos + 1, must + 1, have_max + 1, remaining, true, ch, f);
            ch.rem_used &= !bit;
            return more && self.walk(pos + 1, must, have_max, remaining, false, ch, f);
        }
        if pos < rem_len + classes.len() {
            return self.walk_class(pos, pos - rem_len, must, have_max, remaining, ch, f);
        }
        let fr = &self.free[pos - rem_len - classes.len()];
        let avail = self.free_avail(fr, ch);
        let remaining = remaining - u64::from(avail) * fr.most;
        // Every free group makes some mana. Skip the tap counts the next walk would
        // reject before checking payment, even if every later source made its maximum.
        let min_taps = self
            .cost
            .exact_total
            .saturating_sub(have_max + remaining)
            .div_ceil(fr.most);
        let max_taps = u64::from(avail).min(self.cost.exact_total - must);
        for n in min_taps..=max_taps {
            let n_u8 = u8::try_from(n).expect("fits u8");
            let more = choose_outcomes(self.sources, fr, 0, n_u8, ch, &mut |ch| {
                self.walk(
                    pos + 1,
                    must + n,
                    have_max + n * fr.most,
                    remaining,
                    n > 0,
                    ch,
                    f,
                )
            });
            if !more {
                return false;
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_class(
        &self,
        pos: usize,
        ci: usize,
        must: u64,
        have_max: u64,
        remaining: u64,
        ch: &mut Chosen<L>,
        f: &mut impl FnMut(&Chosen<L>, [L::Mana; KINDS]) -> Option<bool>,
    ) -> bool {
        let c = &self.sources.classes()[ci];
        let avail = if self.sources.waits_for_part(ci, &ch.taps) {
            0
        } else {
            avail_class(self.sources, &ch.taps, ci)
        };
        let amount = u64::from(c.amount);
        // The initial bound counted both alternatives of a twin. Keep the original
        // contribution here even when earlier taps have taken some of its members.
        let remaining = remaining - u64::from(c.count()) * amount;
        let max_taps = if c.is_alternative() && !self.tap_alternatives {
            0
        } else {
            u64::from(avail).min(self.cost.exact_total - must)
        };
        let base_len = ch.plain.len();
        for n in 0..=max_taps {
            // Test the total before enumerating color assignments for this many taps.
            let more = have_max + n * amount;
            if more + remaining < self.cost.exact_total {
                continue;
            }
            let n_u8 = u8::try_from(n).expect("fits u8");
            ch.taps[ci] += n_u8;
            let ci_u8 = u8::try_from(ci).expect("fits u8");
            let keep_going = choose_class_colors(ci_u8, c.kinds, 0, n_u8, ch, &mut |ch| {
                self.walk(pos + 1, must + n, more, remaining, n > 0, ch, f)
            });
            ch.plain.truncate(base_len);
            ch.taps[ci] -= n_u8;
            if !keep_going {
                return false;
            }
        }
        true
    }

    /// The unrestricted pool made by `ch`, if it fits in the layout and all the mana
    /// chosen (including restricted mana) pays the cost.
    fn paying_pool(&self, ch: &Chosen<L>) -> Option<[L::Mana; KINDS]> {
        let pool = unrestricted(self.pool, self.sources, ch)?;
        let memory = self.sources.has_memory();
        if !memory && self.cost.minimum_symbols.hybrid.is_empty() {
            let enough_colors = pool
                .iter()
                .zip(self.cost.minimum_symbols.symbols)
                .all(|(n, need)| n.to_u64() >= need);
            let total: u64 = pool.iter().fold(0u64, |a, n| a.saturating_add(n.to_u64()));
            return (enough_colors && total >= self.cost.exact_total).then_some(pool);
        }
        let mut units = if memory {
            restricted_units(self.sources, ch)
        } else {
            RichSupply::NONE
        };
        for (k, &n) in pool.iter().enumerate() {
            if !n.is_zero() {
                units.add(1 << k, n.to_i64());
            }
        }
        (units.total() >= self.cost.exact_total && units.pays(self.cost.minimum_symbols))
            .then_some(pool)
    }
}

/// `pool` and the mana `ch` chose that may pay a price, by kind: `None` where one kind is more
/// than the layout holds.
pub(super) fn unrestricted<L: Layout>(
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    ch: &Chosen<L>,
) -> Option<[L::Mana; KINDS]> {
    let classes = sources.classes();
    let mut made = pool;
    for &(ci, color) in &ch.plain {
        let c = &classes[usize::from(ci)];
        if !c.is_restricted() {
            made[usize::from(color)] = made[usize::from(color)].checked_add(c.amount.into())?;
        }
    }
    for step in &ch.steps {
        for (k, &n) in step.made.iter().enumerate() {
            made[k] = made[k].checked_add(n)?;
        }
    }
    Some(made)
}

/// The units of the mana `ch` chose that pays only the cost: the remembered mana, the mana of
/// restricted classes, and the restricted mana of any chosen extra steps.
pub(super) fn restricted_units<L: Layout>(sources: &Sources<L>, ch: &Chosen<L>) -> RichSupply {
    let mut units = RichSupply::NONE;
    for (ri, &(_, kind, _)) in sources.remembered().iter().enumerate() {
        if ch.rem_used & (1 << ri) != 0 {
            units.add(1 << kind, 1_u8.into());
        }
    }
    for &(ci, color) in &ch.plain {
        let c = &sources.classes()[usize::from(ci)];
        if c.is_restricted() {
            units.add(1 << color, c.amount.into());
        }
    }
    for step in &ch.steps {
        for (k, &n) in step.restricted_made.iter().enumerate() {
            if !n.is_zero() {
                units.add(1 << k, n.to_i64());
            }
        }
    }
    units
}

/// `cost` less what the mana `ch` chose (plus any `extra_restricted` from priced steps) that pays
/// only the cost pays of it, together with how much restricted mana from steps was spent.
pub(super) fn after_restricted<L: Layout>(
    cost: ManaCost<u64, u64>,
    sources: &Sources<L>,
    ch: &Chosen<L>,
    extra_restricted: [u32; KINDS],
) -> (ManaCost<u64, u64>, [u32; KINDS]) {
    let mut cost = cost;
    for (ri, &(_, kind, _)) in sources.remembered().iter().enumerate() {
        if ch.rem_used & (1 << ri) != 0 {
            super::super::pool::pay_unit(&mut cost, usize::from(kind));
        }
    }
    for &(ci, color) in &ch.plain {
        let c = &sources.classes()[usize::from(ci)];
        if c.is_restricted() {
            for _ in 0..c.amount {
                super::super::pool::pay_unit(&mut cost, usize::from(color));
            }
        }
    }
    let mut step_spend = [0u32; KINDS];
    for step in &ch.steps {
        for (k, &n) in step.restricted_made.iter().enumerate() {
            for _ in 0..n.to_u64() {
                if super::super::pool::helps(cost, k) {
                    super::super::pool::pay_unit(&mut cost, k);
                    step_spend[k] += 1;
                }
            }
        }
    }
    for (k, &n) in extra_restricted.iter().enumerate() {
        for _ in 0..n {
            if super::super::pool::helps(cost, k) {
                super::super::pool::pay_unit(&mut cost, k);
                step_spend[k] += 1;
            }
        }
    }
    (cost, step_spend)
}

fn avail_class<L: Layout>(sources: &Sources<L>, taps: &Taps<L>, i: usize) -> u8 {
    let c = &sources.classes()[i];
    let twin_taps = c.twin().map_or(0, |tw| taps[usize::from(tw)]);
    // Remaining untapped sources in this class; saturating at 0 means none left.
    c.count().saturating_sub(taps[i]).saturating_sub(twin_taps)
}

/// Calls `f` with each way of choosing the colors of `left` more members of class `ci`, which
/// makes `kinds`, among kinds `from` onward, pushed onto `ch.plain`.
fn choose_class_colors<L: Layout>(
    ci: u8,
    kinds: u8,
    from: usize,
    left: u8,
    ch: &mut Chosen<L>,
    f: &mut impl FnMut(&mut Chosen<L>) -> bool,
) -> bool {
    if left == 0 {
        return f(ch);
    }
    let base = ch.plain.len();
    for k in from..KINDS {
        if kinds & (1 << k) == 0 {
            continue;
        }
        let rest_mask = kinds & !((1u8 << (k + 1)).wrapping_sub(1));
        let min_n = if rest_mask == 0 { left } else { 0 };
        let color = u8::try_from(k).expect("fits u8");
        for n in (min_n..=left).rev() {
            ch.plain
                .extend(std::iter::repeat_n((ci, color), usize::from(n)));
            let cont = if n == left {
                f(ch)
            } else {
                choose_class_colors(ci, kinds, k + 1, left - n, ch, f)
            };
            ch.plain.truncate(base);
            if !cont {
                return false;
            }
        }
        return true;
    }
    true
}

/// Calls `f` with each way of choosing the outcomes of `left` more members of `fr`, among its
/// outcomes `from` onward, each tapping the first unused member, pushed onto `ch.steps`.
fn choose_outcomes<L: Layout>(
    sources: &Sources<L>,
    fr: &Free<L::Mana>,
    from: usize,
    left: u8,
    ch: &mut Chosen<L>,
    f: &mut impl FnMut(&mut Chosen<L>) -> bool,
) -> bool {
    if left == 0 {
        return f(ch);
    }
    let Some(&(made, restricted_made, _)) = fr.outcomes.get(from) else {
        return true;
    };
    let min_n = if from + 1 == fr.outcomes.len() {
        left
    } else {
        0
    };
    // Take the first unused members in order. Every tap from the same extra class
    // uses the same activation, so it can add its steps together.
    let base = ch.steps.len();
    let used_before = ch.extra_used;
    let mut unassigned = left;
    for &(extra, ref acts) in &fr.members {
        let ei = usize::from(extra);
        let used = &mut ch.extra_used[ei];
        let count = unassigned.min(sources.extras[ei].count - *used);
        if count == 0 {
            continue;
        }
        *used += count;
        ch.steps.extend(std::iter::repeat_n(
            Step {
                extra,
                activation: acts[from],
                price_spend: [0; KINDS],
                made,
                restricted_made,
            },
            usize::from(count),
        ));
        unassigned -= count;
        if unassigned == 0 {
            break;
        }
    }
    debug_assert_eq!(unassigned, 0, "enough unused members");
    // Remove one tap between branches to reuse their shared prefix.
    let mut n = left;
    loop {
        let cont = if n == left {
            f(ch)
        } else {
            choose_outcomes(sources, fr, from + 1, left - n, ch, f)
        };
        if !cont || n == min_n {
            ch.steps.truncate(base);
            ch.extra_used = used_before;
            return cont;
        }
        let step = ch.steps.pop().expect("one step between consecutive counts");
        ch.extra_used[usize::from(step.extra)] -= 1;
        n -= 1;
    }
}
