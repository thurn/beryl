//! Sequence plan search for priced and multi-term mana abilities.
//!
//! A sequence activates its priced mana abilities in some order, each paying its price from the
//! pool as it then stands. The other sources it taps, the plain classes and the extras whose
//! abilities all lack a price ([`Free`]), make the same mana whenever they are activated, so a
//! sequence activates them all first. The search therefore branches only on which priced
//! activations a payment makes. For each choice, one [`Walk`] chooses the other sources for the
//! cost and the prices together, and [`PlanSearch::order`] finds the orders of the priced
//! activations whose prices the pool pays.
//!
//! Implements: none. Enumerates non-wasteful payment sequences for `mana::rich`.

use beryl_kernel::{Number as _, UnsignedNumber as _};

use crate::bitboard::Bitboard;
use crate::card::ManaCost;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Table};
use crate::replacement::event::Sink;
use crate::state::State;
use crate::table::GameTable;

use super::super::remembered::Paying;
use super::super::solver::{Plan, PlanRef, Plans, Scored};
use super::super::sources::Sources;
use super::super::{CLASSES, KINDS, Taps};
use super::walk::{Chosen, Free, Walk, after_restricted, is_free, restricted_units, unrestricted};
use super::{Sequence, Step, each_pool_payment, pays_from_state, pays_with_sources};

/// Adds to `out` the plans of a payment of `cost` by `player` with none of `exclude`, for what
/// `paying` is for, that activate the sources the classes of `sources` cannot say
/// (`Sources::extras`), each as [`super::super::plans_accepting`] offers a plan: kept only where
/// `accepted` takes it, and one for each outcome. Replacing a plan clears its cached score.
/// Under `greedy`, the first such plan alone, and only where `out` holds none.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(in crate::mana) fn plans<L: Layout>(
    s: &State<L>,
    _t: &GameTable,
    _sink: &mut Sink<L>,
    (player, cost, _exclude, _paying): (
        Seat,
        ManaCost<impl beryl_kernel::UnsignedNumber>,
        Bitboard<L::Slot>,
        Paying<L>,
    ),
    greedy: bool,
    accepted: &mut impl FnMut(PlanRef<'_, L>) -> bool,
    sources: &Sources<L>,
    out: &mut Plans<L>,
    scores: &mut [Scored],
) -> Result<(), Full> {
    if sources.extras.is_empty() {
        return Ok(());
    }
    if greedy && !out.is_empty() {
        return Ok(());
    }
    let init_pool = s.player(player).mana().amounts();
    run_search(
        s,
        player,
        cost,
        sources,
        &mut |entry, sequence, extra_used, full, stop| {
            // Whether the plan is wasteful costs far more to ask than the rest, so it is asked last.
            let candidate = PlanRef {
                plan: &entry,
                sequence: Some(&sequence),
            };
            let outcome = sources.outcome(candidate);
            let same = out.iter().position(|q| sources.outcome(q) == outcome);
            if same.is_some_and(|pos| {
                plan_taps(candidate) >= plan_taps(out.get(pos).expect("a matching plan"))
            }) {
                return;
            }
            let Ok(wasteful) = is_wasteful(
                init_pool,
                sources,
                &entry.taps,
                extra_used,
                entry.remembered,
                cost,
            ) else {
                *full = true;
                return;
            };
            if wasteful || !accepted(candidate) {
                return;
            }
            if let Some(pos) = same {
                out.replace(pos, entry, Some(sequence));
                if let Some(cached) = scores.get_mut(pos) {
                    *cached = None;
                }
            } else if out.push_rich(entry, sequence).is_err() {
                *full = true;
            } else if greedy {
                *stop = true;
            }
        },
    )
}

/// Calls `on_plan` with each non-wasteful rich plan paying `cost` from `player`'s pool and
/// `sources`. Stops early if `on_plan` returns `false`.
#[cold]
#[inline(never)]
pub(in crate::mana) fn each_plan<L: Layout>(
    s: &State<L>,
    player: Seat,
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
    sources: &Sources<L>,
    _greedy: bool,
    on_plan: &mut impl FnMut(Plan<L>, Sequence<L::Mana>) -> bool,
) -> Result<(), Full> {
    let init_pool = s.player(player).mana().amounts();
    run_search(
        s,
        player,
        cost,
        sources,
        &mut |entry, sequence, extra_used, full, stop| {
            let Ok(wasteful) = is_wasteful(
                init_pool,
                sources,
                &entry.taps,
                extra_used,
                entry.remembered,
                cost,
            ) else {
                *full = true;
                return;
            };
            if !wasteful && !on_plan(entry, sequence) {
                *stop = true;
            }
        },
    )
}

fn run_search<L: Layout>(
    s: &State<L>,
    player: Seat,
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
    sources: &Sources<L>,
    on_plan: &mut impl FnMut(Plan<L>, Sequence<L::Mana>, &[u8; CLASSES], &mut bool, &mut bool),
) -> Result<(), Full> {
    if sources.extras.is_empty() || !pays_with_sources(s, player, cost, sources)? {
        return Ok(());
    }
    let mut options = Vec::new();
    for (ei, extra) in sources.extras.iter().enumerate() {
        if is_free(sources, ei) {
            continue;
        }
        for (ai, act) in extra.activations.iter().enumerate() {
            act.each_made_split(&mut |made, restricted_made| {
                options.push(Priced {
                    extra: u8::try_from(ei).expect("fits u8"),
                    activation: u8::try_from(ai).expect("fits u8"),
                    price: act.price,
                    made,
                    restricted_made,
                });
                Ok(true)
            })?;
        }
    }
    let free = Free::of(sources)?;
    let mut ctx = PlanSearch {
        init_pool: s.player(player).mana().amounts(),
        cost: cost.map_generic(beryl_kernel::UnsignedNumber::to_u32),
        sources,
        options,
        on_plan,
        full: false,
        stop: false,
    };
    ctx.search(&free, 0, &mut [0; CLASSES], &mut Vec::new());
    if ctx.full { Err(Full) } else { Ok(()) }
}

/// An activation of a priced extra a plan may make, with what it makes; the payment of its
/// price is chosen once the order of the activations is.
#[derive(Clone, Copy)]
struct Priced<M> {
    extra: u8,
    activation: u8,
    price: ManaCost,
    made: [M; KINDS],
    restricted_made: [M; KINDS],
}

struct PlanSearch<
    'a,
    L: Layout,
    F: FnMut(Plan<L>, Sequence<L::Mana>, &[u8; CLASSES], &mut bool, &mut bool),
> {
    init_pool: [L::Mana; KINDS],
    cost: ManaCost<u32>,
    sources: &'a Sources<L>,
    /// Every activation of every extra with a priced ability, for each thing it can make.
    options: Vec<Priced<L::Mana>>,
    on_plan: &'a mut F,
    full: bool,
    stop: bool,
}

impl<L: Layout, F: FnMut(Plan<L>, Sequence<L::Mana>, &[u8; CLASSES], &mut bool, &mut bool)>
    PlanSearch<'_, L, F>
{
    fn done(&self) -> bool {
        self.stop || self.full
    }

    /// Plans for the priced activations `chosen`, indices into `options` in order, and for
    /// each way of adding more of `options` from `from` onward. `used` counts the members of
    /// each extra `chosen` activates.
    fn search(
        &mut self,
        free: &[Free<L::Mana>],
        from: usize,
        used: &mut [u8; CLASSES],
        chosen: &mut Vec<usize>,
    ) {
        self.finish(free, used, chosen);
        for i in from..self.options.len() {
            if self.done() {
                return;
            }
            let ei = usize::from(self.options[i].extra);
            if used[ei] >= self.sources.extras[ei].count {
                continue;
            }
            used[ei] += 1;
            chosen.push(i);
            // Activations that are already wasteful lead only to wasteful plans: more sources
            // never make one less so.
            let taps: Taps<L> = Table::filled(0);
            let wasteful = is_wasteful(self.init_pool, self.sources, &taps, used, 0, self.cost);
            match wasteful {
                Ok(false) => self.search(free, i, used, chosen),
                Ok(true) => {}
                Err(Full) => self.full = true,
            }
            chosen.pop();
            used[ei] -= 1;
        }
    }

    /// Offers the plans that make the priced activations `chosen` and tap other sources.
    fn finish(&mut self, free: &[Free<L::Mana>], used: &[u8; CLASSES], chosen: &[usize]) {
        let mut symbols = self.cost.map_generic(|_| 0);
        let mut total = u64::from(self.cost.total(0));
        let mut pool = self.init_pool;
        for &i in chosen {
            let option = self.options[i];
            total += u64::from(option.price.total(0));
            // The walk requires the full total and the symbols that fit in these fields.
            // Any unrepresented symbols only relax its color test. A failed exact payment
            // makes the walk keep adding sources up to the full total.
            for (symbol, more) in symbols.symbols.iter_mut().zip(option.price.symbols) {
                *symbol = symbol.saturating_add(more);
            }
            symbols.hybrid = symbols.hybrid.plus(option.price.hybrid);
            for (p, (&m, &rm)) in pool
                .iter_mut()
                .zip(option.made.iter().zip(&option.restricted_made))
            {
                // More mana of one kind than the layout holds: the game goes on in a larger one.
                let Some(sum) = p.checked_add(m).and_then(|s| s.checked_add(rm)) else {
                    self.full = true;
                    return;
                };
                *p = sum;
            }
        }
        let walk = Walk::new(symbols, total, pool, self.sources, free);
        walk.each(*used, &mut |ch, pool| {
            if chosen.is_empty() {
                if ch.steps.is_empty() {
                    // A payment with no extra activation is the plain path's plan.
                    return Some(true);
                }
                return self
                    .pay_cost(ch, pool, [0; KINDS], &ch.steps)
                    .then_some(!self.done());
            }
            let mut order = chosen.to_vec();
            let mut paid = false;
            loop {
                paid |= self.order(ch, &order);
                if self.done() || !next_permutation(&mut order) {
                    break;
                }
            }
            paid.then_some(!self.done())
        });
    }

    /// Offers the plans that tap what `ch` chose and then make the priced activations `order`
    /// in that order, for each way of paying their prices from the pool; whether there is one.
    fn order(&mut self, ch: &Chosen<L>, order: &[usize]) -> bool {
        let Some(pool) = unrestricted(self.init_pool, self.sources, ch) else {
            self.full = true;
            return false;
        };
        let mut steps = ch.steps.clone();
        let mut paid = false;
        self.pay_prices(ch, order, pool, [0; KINDS], &mut steps, &mut paid);
        paid
    }

    #[allow(clippy::too_many_arguments)]
    fn pay_prices(
        &mut self,
        ch: &Chosen<L>,
        order: &[usize],
        pool: [L::Mana; KINDS],
        extra_restricted: [u32; KINDS],
        steps: &mut Vec<Step<L::Mana>>,
        paid: &mut bool,
    ) {
        let Some((&first, rest)) = order.split_first() else {
            *paid |= self.pay_cost(ch, pool, extra_restricted, steps);
            return;
        };
        let option = self.options[first];
        let payments = each_pool_payment(pool, option.price, &mut |price_spend, left| {
            let mut after = left;
            for (p, &m) in after.iter_mut().zip(&option.made) {
                *p = p.checked_add(m).ok_or(Full)?;
            }
            let mut next_res = extra_restricted;
            for (r, &m) in next_res.iter_mut().zip(&option.restricted_made) {
                *r = r.checked_add(m.to_u32()).ok_or(Full)?;
            }
            steps.push(Step {
                extra: option.extra,
                activation: option.activation,
                price_spend,
                made: option.made,
                restricted_made: option.restricted_made,
            });
            self.pay_prices(ch, rest, after, next_res, steps, paid);
            steps.pop();
            Ok(!self.done())
        });
        self.full |= payments.is_err();
    }

    fn pay_cost(
        &mut self,
        ch: &Chosen<L>,
        pool: [L::Mana; KINDS],
        extra_restricted: [u32; KINDS],
        steps: &[Step<L::Mana>],
    ) -> bool {
        let (rest, restricted_spend) = if self.sources.has_memory() {
            let mut units = restricted_units(self.sources, ch);
            for (k, &n) in extra_restricted.iter().enumerate() {
                if n > 0 {
                    let Some(n) = L::ManaSupply::try_from_i64(n.into()) else {
                        self.full = true;
                        return false;
                    };
                    units.add(1 << k, n);
                }
            }
            for (k, &n) in pool.iter().enumerate() {
                units.add(1 << k, n.into());
            }
            if !units.pays(self.cost) {
                return false;
            }
            after_restricted(self.cost, self.sources, ch, extra_restricted)
        } else {
            (self.cost, [0; KINDS])
        };
        let Some(final_spend) = exact_concrete_spend(pool, rest) else {
            return false;
        };
        let mut left = pool;
        for (l, &s) in left.iter_mut().zip(&final_spend) {
            *l -= L::Mana::try_from_i64(s.into()).expect("bounded by the pool");
        }
        let found = Plan {
            spend: [L::Mana::ZERO; KINDS],
            taps: ch.taps.clone(),
            left,
            remembered: ch.rem_used,
            sequence: None,
        };
        let sequence = Sequence {
            plain: ch.plain.clone(),
            steps: steps.to_vec(),
            final_spend,
            restricted_spend,
        };
        // The walk began from the members the priced activations use.
        (self.on_plan)(
            found,
            sequence,
            &ch.extra_used,
            &mut self.full,
            &mut self.stop,
        );
        true
    }
}

/// Rearranges `order` into the next greater permutation, as C++'s `next_permutation`: false,
/// leaving it sorted, after the greatest.
fn next_permutation(order: &mut [usize]) -> bool {
    let Some(i) = order.windows(2).rposition(|w| w[0] < w[1]) else {
        order.reverse();
        return false;
    };
    let j = order
        .iter()
        .rposition(|&x| x > order[i])
        .expect("a greater element");
    order.swap(i, j);
    order[i + 1..].reverse();
    true
}

/// Total number of sources a plan taps (plain sources plus rich steps).
fn plan_taps<L: Layout>(plan: PlanRef<'_, L>) -> usize {
    let base: usize = plan.taps.as_slice().iter().map(|&n| usize::from(n)).sum();
    let extra = plan.sequence.map_or(0, |seq| seq.steps.len());
    base + extra
}

/// Whether `cost` could still be paid from `init_pool` with one fewer extra activation or one
/// fewer plain tap than this plan used.
fn is_wasteful<L: Layout>(
    init_pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    plan_taps: &Taps<L>,
    extra_used: &[u8; CLASSES],
    rem_used: u8,
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
) -> Result<bool, Full> {
    if !sources.has_memory() {
        if let Some(wasteful) = super::payability::wasteful_with_free_sources(
            init_pool, sources, plan_taps, extra_used, cost,
        ) {
            return Ok(wasteful);
        }
        if removing_any_falls_short(init_pool, sources, plan_taps, extra_used, cost.total(0)) {
            return Ok(false);
        }
    }
    let mut base_taps: Taps<L> = Table::filled(0);
    for (i, c) in sources.classes().iter().enumerate() {
        if !c.is_twin() {
            let used_here = plan_taps[i] + c.twin().map_or(0, |tw| plan_taps[usize::from(tw)]);
            // Remaining untapped sources in this class; saturating at 0 means none left.
            base_taps[i] = c.count().saturating_sub(used_here);
        }
    }
    let mut base_extra = [0u8; CLASSES];
    for (i, e) in sources.extras.iter().enumerate() {
        // Remaining unused activations in this extra class; saturating at 0 means none left.
        base_extra[i] = e.count.saturating_sub(extra_used[i]);
    }
    let all_rem = if sources.remembered().is_empty() {
        0
    } else {
        u8::try_from((1u16 << sources.remembered().len()) - 1).expect("at most 4 remembered")
    };
    let rem_unused = all_rem & !rem_used;
    for (i, &n) in extra_used.iter().enumerate() {
        if n == 0 {
            continue;
        }
        let mut fewer = base_extra;
        fewer[i] += 1;
        if pays_from_state(init_pool, sources, &base_taps, rem_unused, &fewer, cost)? {
            return Ok(true);
        }
    }
    for (i, c) in sources.classes().iter().enumerate() {
        if plan_taps[i] == 0 || c.is_twin() {
            continue;
        }
        let mut fewer = base_taps.clone();
        fewer[i] += 1;
        if pays_from_state(init_pool, sources, &fewer, rem_unused, &base_extra, cost)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Upper bounds the mana a plan with one fewer activation could make when every source
/// belongs to just one class and there is no restricted or remembered mana. For a priced
/// activation the gross output is still an upper bound.
fn removing_any_falls_short<L: Layout>(
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    taps: &Taps<L>,
    extra_used: &[u8; CLASSES],
    cost: u32,
) -> bool {
    let mut total: u64 = pool.iter().map(|n| u64::from(n.to_u32())).sum();
    let mut least = None::<u64>;
    let classes = sources
        .classes()
        .iter()
        .zip(taps.as_slice())
        .map(|(class, &count)| (u64::from(class.amount), count));
    let extras = sources
        .extras
        .iter()
        .zip(extra_used)
        .map(|(extra, &count)| (extra.most, count));
    for (amount, count) in classes.chain(extras) {
        if count != 0 {
            total += amount * u64::from(count);
            least = Some(least.map_or(amount, |small| small.min(amount)));
        }
    }
    least.is_none_or(|least| total - least < u64::from(cost))
}

fn exact_concrete_spend(
    avail: [impl beryl_kernel::UnsignedNumber; KINDS],
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
) -> Option<[u32; KINDS]> {
    let mut spend = [0u32; KINDS];
    let mut left = avail.map(beryl_kernel::UnsignedNumber::to_u32);
    for (k, &need) in cost.symbols.iter().enumerate() {
        let need = u32::from(need);
        if left[k] < need {
            return None;
        }
        left[k] -= need;
        spend[k] += need;
    }
    if !cost.hybrid.is_empty() {
        let hybrids: Vec<(u8, u8)> = cost.hybrid.pairs().collect();
        if !pay_hybrids(&hybrids, 0, &mut left, &mut spend) {
            return None;
        }
    }
    let mut generic = beryl_kernel::UnsignedNumber::to_u32(cost.generic);
    for k in 0..KINDS {
        let take = left[k].min(generic);
        left[k] -= take;
        spend[k] += take;
        generic -= take;
    }
    (generic == 0).then_some(spend)
}

fn pay_hybrids(
    hybrids: &[(u8, u8)],
    ix: usize,
    left: &mut [u32; KINDS],
    spend: &mut [u32; KINDS],
) -> bool {
    let Some(&(pair, count)) = hybrids.get(ix) else {
        return true;
    };
    let a = pair.trailing_zeros() as usize;
    let b = (pair & !(1 << a)).trailing_zeros() as usize;
    let count = u32::from(count);
    let max_a = left[a].min(count);
    for na in (0..=max_a).rev() {
        let nb = count - na;
        if nb <= left[b] {
            left[a] -= na;
            left[b] -= nb;
            spend[a] += na;
            spend[b] += nb;
            if pay_hybrids(hybrids, ix + 1, left, spend) {
                return true;
            }
            left[a] += na;
            left[b] += nb;
            spend[a] -= na;
            spend[b] -= nb;
        }
    }
    false
}
