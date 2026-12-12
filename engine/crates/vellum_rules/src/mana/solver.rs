//! The payment plans offered: which sources a plan taps and which floating mana it spends.
//!
//! Implements: none. Enumerates mana payments for the engine to offer.

mod choice;
mod costly;
mod floating;

use vellum_card::mana::SymbolCount;
use vellum_kernel::{Number as _, UnsignedNumber};

use std::cell::Cell;

use crate::bitboard::Bitboard;
use crate::card::ManaCost;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Table};
use crate::replacement::event::Sink;
use crate::state::State;
use crate::table::{Capability, GameTable};

use super::colors;
use super::lookahead::{Later, later_costs, looking_ahead, still_payable};
use super::remembered::Paying;
use super::sources::{Class, Sources};
pub(super) use super::units::fixed_units;
use super::{CLASSES, KINDS, Taps, units::Supply, units::sum_mana};
use choice::MOST_PLANS_WEIGHED;
pub(super) use choice::RankedPlans;
use choice::Rating;
pub use choice::{Plan, PlanRef, Plans};
use costly::{costliest_last, drop_costlier, same_price};
use floating::floats_for_nothing;

/// Calls `f` with every plan that pays `cost` exactly with no source tapped in vain, in
/// greedy order: the most floating mana first, then the least flexible sources. `f`
/// returns false to stop.
pub(super) fn each_plan<L: Layout>(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    f: &mut dyn FnMut(&Plan<L>) -> bool,
) -> Result<(), Full> {
    if super::big_pool::should_use::<L>(sum_mana(pool), cost.total(0)) {
        return super::big_pool::each_plan(cost, pool, sources, f);
    }
    each_plan_plain(cost, pool, sources, f)
}

pub(super) fn each_plan_plain<L: Layout>(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    f: &mut dyn FnMut(&Plan<L>) -> bool,
) -> Result<(), Full> {
    let (total, pool_sum) = (cost.total(0), sum_mana(pool));
    let mut rem = pool_sum;
    if sources.has_memory() {
        rem = rem.saturating_add(u64::try_from(sources.remembered().len()).unwrap_or(u64::MAX));
    }
    for c in sources.classes() {
        rem = rem.saturating_add(u64::from(c.count()) * u64::from(c.amount));
    }
    if rem < total {
        return Ok(());
    }
    let start = if pool_sum == 0 { KINDS } else { 0 };
    let mut plan = Plan::default();
    let w = if sources.has_memory() {
        walk::<L, true>
    } else {
        walk::<L, false>
    };
    w(cost, total, pool, sources, start, 0, 0, rem, &mut plan, f)?;
    Ok(())
}

/// The plan search: positions `0..KINDS` choose floating mana to spend, the next whether to
/// spend each mana that remembers the payment accepts, and the rest how many sources of each
/// class to tap. `must` counts the units that must be spent so far, `have_max` the most mana
/// chosen positions can make together, and `rem` an upper bound on mana from positions still to
/// visit. `MEMORY`: whether the sources have a restricted class or the pool mana that
/// remembers ([`Sources::has_memory`]), so that a search of any other payment reads none of it.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn walk<L: Layout, const MEMORY: bool>(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    total: u64,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    position: usize,
    must: u64,
    have_max: u64,
    rem: u64,
    plan: &mut Plan<L>,
    f: &mut dyn FnMut(&Plan<L>) -> bool,
) -> Result<bool, Full> {
    let classes = sources.classes();
    let remembered = if MEMORY {
        sources.remembered().len()
    } else {
        0
    };
    if position == KINDS + remembered + classes.len() || must == total {
        if !sources.has_several() {
            if must == total && super::units::exact_pays::<L, MEMORY>(cost, sources, plan) {
                let mut left = pool;
                for (l, &spent) in left.iter_mut().zip(&plan.spend) {
                    *l -= spent;
                }
                plan.left = left;
                return Ok(f(plan));
            }
            return Ok(true);
        }
        return match complete::<L, MEMORY>(cost, total, pool, sources, plan)? {
            Some((left, has_several))
                if !has_several || !wasteful::<L, MEMORY>(cost, total, pool, sources, plan)? =>
            {
                plan.left = left;
                Ok(f(plan))
            }
            _ => Ok(true),
        };
    }
    if position < KINDS {
        let held = pool[position].to_u64();
        let next_rem = rem - held;
        for n in (0..=held.min(total - must)).rev() {
            if have_max.saturating_add(n).saturating_add(next_rem) < total {
                break;
            }
            plan.spend[position] = L::Mana::try_from_u64(n).expect("bounded by the pool");
            if !walk::<L, MEMORY>(
                cost,
                total,
                pool,
                sources,
                position + 1,
                must + n,
                have_max + n,
                next_rem,
                plan,
                f,
            )? {
                return Ok(false);
            }
        }
        plan.spend[position] = L::Mana::ZERO;
        return Ok(true);
    }
    if MEMORY && position < KINDS + remembered {
        let bit = 1 << (position - KINDS);
        let next_rem = rem - 1;
        for spent in [true, false] {
            let add = u64::from(spent);
            if must + add > total {
                continue;
            }
            if have_max + add + next_rem < total {
                break;
            }
            plan.remembered = if spent {
                plan.remembered | bit
            } else {
                plan.remembered & !bit
            };
            if !walk::<L, MEMORY>(
                cost,
                total,
                pool,
                sources,
                position + 1,
                must + add,
                have_max + add,
                next_rem,
                plan,
                f,
            )? {
                return Ok(false);
            }
        }
        plan.remembered &= !bit;
        return Ok(true);
    }
    let i = position - KINDS - remembered;
    let class = classes[i];
    let next_rem = rem - u64::from(class.count()) * u64::from(class.amount);
    // A permanent tapped for its other class's mana is tapped for this one's too.
    let room = match class.is_twin().then(|| class.twin()).flatten() {
        Some(twin) if MEMORY => class.count() - plan.taps[usize::from(twin)],
        _ if sources.waits_for_part(i, &plan.taps) => 0,
        _ => class.count(),
    };
    for n in (0..=room).rev() {
        // Every tapped source spends at least one of its mana.
        if must + u64::from(n) > total {
            continue;
        }
        let add_max = u64::from(n) * u64::from(class.amount);
        if have_max + add_max + next_rem < total {
            break;
        }
        plan.taps[i] = n;
        let next_must = must + if class.amount == 1 { u64::from(n) } else { 0 };
        if !walk::<L, MEMORY>(
            cost,
            total,
            pool,
            sources,
            position + 1,
            next_must,
            have_max + add_max,
            next_rem,
            plan,
            f,
        )? {
            return Ok(false);
        }
    }
    plan.taps[i] = 0;
    Ok(true)
}

/// How many units each tapped class spends under `plan`, and whether those units with `fixed`
/// ([`fixed_units`]) pay `cost`: all of a one-mana source's, and of the sources that make
/// several, `need` spread over them, at least one each. The first spread tried gives each such
/// class in order as much as it can. Where the sources of several mana make different kinds,
/// the spread decides what they pay: Mana Crypt's {C}{C} and a sacrificed Svyelunite Temple's
/// {U}{U} pay {1}{U}{U} only with both of the Temple's mana spent. There each spread is tried
/// in turn until one pays, and the first is kept where none does.
pub(super) fn spent_by_class<L: Layout>(
    sources: &Sources<L>,
    plan: &Plan<L>,
    need: u32,
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    fixed: Supply<L>,
) -> (L::Table<u32, CLASSES>, bool) {
    let classes = sources.classes();
    let mut spent: L::Table<u32, CLASSES> = Table::filled(0);
    let mut rest = need;
    // The kinds of the tapped sources of several mana, and whether they differ.
    let mut several = None;
    let mut mixed = false;
    for (i, c) in classes.iter().enumerate() {
        let taps = u32::from(plan.taps[i]);
        if c.amount == 1 {
            spent[i] = taps;
        } else if taps > 0 {
            spent[i] = taps;
            rest -= taps;
            mixed |= several.is_some_and(|k| k != c.kinds);
            several = Some(c.kinds);
        }
    }
    let first = spread(classes, plan, 0, rest, &mut spent, &mut |spent| {
        pays_with(classes, spent, cost, fixed)
    });
    // Sources of several mana that all make one kind pay the same however it is spread.
    if first || !mixed {
        return (spent, first);
    }
    let mut tried = spent.clone();
    let mut any = |spent: &L::Table<u32, CLASSES>| pays_with(classes, spent, cost, fixed);
    if spread_all(classes, plan, 0, rest, &mut tried, &mut any) {
        return (tried, true);
    }
    (spent, false)
}

/// Gives each tapped class of several mana from `i` on as much of `rest` as it can make, and
/// says whether `fits` accepts the result. The spread [`spent_by_class`] tries first.
fn spread<L: Layout>(
    classes: &[Class<L>],
    plan: &Plan<L>,
    i: usize,
    mut rest: u32,
    spent: &mut L::Table<u32, CLASSES>,
    fits: &mut dyn FnMut(&L::Table<u32, CLASSES>) -> bool,
) -> bool {
    for (j, c) in classes.iter().enumerate().skip(i) {
        if c.amount > 1 && plan.taps[j] > 0 {
            let room = u32::from(plan.taps[j]) * u32::from(c.amount - 1);
            let more = room.min(rest);
            spent[j] += more;
            rest -= more;
        }
    }
    rest == 0 && fits(spent)
}

/// Tries every spread of `rest` over the tapped classes of several mana from `i` on, the most
/// to the earliest class first, until `fits` accepts one, which `spent` then holds.
fn spread_all<L: Layout>(
    classes: &[Class<L>],
    plan: &Plan<L>,
    i: usize,
    rest: u32,
    spent: &mut L::Table<u32, CLASSES>,
    fits: &mut dyn FnMut(&L::Table<u32, CLASSES>) -> bool,
) -> bool {
    let Some(j) = (i..classes.len()).find(|&j| classes[j].amount > 1 && plan.taps[j] > 0) else {
        return rest == 0 && fits(spent);
    };
    let room = u32::from(plan.taps[j]) * u32::from(classes[j].amount - 1);
    let base = u32::from(plan.taps[j]);
    for more in (0..=room.min(rest)).rev() {
        spent[j] = base + more;
        if spread_all(classes, plan, j + 1, rest - more, spent, fits) {
            return true;
        }
    }
    spent[j] = base;
    false
}

/// Whether `fixed` and the units the classes of several mana spend under `spent` pay `cost`.
fn pays_with<L: Layout>(
    classes: &[Class<L>],
    spent: &L::Table<u32, CLASSES>,
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    fixed: Supply<L>,
) -> bool {
    let mut units = fixed;
    for (c, &n) in classes.iter().zip(spent.iter()) {
        if c.amount > 1 {
            let n = u16::try_from(n).expect("at most a byte of taps times a byte of mana");
            units.add(c.kinds, n.into());
        }
    }
    units.pays(cost)
}

type Completion<L> = ([<L as Layout>::Mana; KINDS], bool);

/// Checks a plan's tap counts and floating spend: the mana it leaves floating when they pay
/// `cost` exactly, and whether the plan tapped any source making several mana.
fn complete<L: Layout, const MEMORY: bool>(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    total: u64,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    plan: &Plan<L>,
) -> Result<Option<Completion<L>>, Full> {
    let classes = sources.classes();
    let mut must = sum_mana(plan.spend);
    if MEMORY {
        must = must.saturating_add(u64::from(plan.remembered.count_ones()));
    }
    let mut several_taps = 0u64;
    let mut several_make = 0u64;
    for (i, c) in classes.iter().enumerate() {
        let taps = u64::from(plan.taps[i]);
        if c.amount == 1 {
            must = must.saturating_add(taps);
        } else {
            several_taps += taps;
            several_make += taps * u64::from(c.amount);
        }
    }
    let need = match total.checked_sub(must) {
        Some(n) if several_taps <= n && n <= several_make && (several_taps > 0 || n == 0) => n,
        _ => return Ok(None),
    };
    let subtract_spend = || {
        let mut left = pool;
        for (l, &spent) in left.iter_mut().zip(&plan.spend) {
            *l -= spent;
        }
        left
    };
    if several_taps == 0 {
        return Ok(super::units::exact_pays::<L, MEMORY>(cost, sources, plan)
            .then(|| (subtract_spend(), false)));
    }
    let fixed = fixed_units::<L, MEMORY>(sources, plan);
    let need = u32::try_from(need).unwrap_or(u32::MAX);
    let (spent, pays) = spent_by_class(sources, plan, need, cost, fixed);
    if !pays {
        return Ok(None);
    }
    let mut left = subtract_spend();
    for (i, c) in classes.iter().enumerate() {
        let made = u32::from(plan.taps[i]) * u32::from(c.amount);
        // A restricted source's unspent mana floats as mana that remembers, apart from the
        // pool's counts (see CR 106.6).
        if made > spent[i] && !(MEMORY && c.is_restricted()) {
            let rem = L::Mana::try_from_i64(i64::from(made - spent[i])).ok_or(Full::here())?;
            let fl = &mut left[lowest_kind(c.kinds)];
            *fl = fl.checked_add(rem).ok_or(Full::here())?;
        }
    }
    Ok(Some((left, true)))
}

/// Whether a paying plan taps a source it could leave untapped, spending the same floating
/// mana: three Plains and a Mana Crypt for {3}{W}, when the Crypt and two Plains pay it. The
/// extra source only turns into floating mana, which tapping it later would make as well, so
/// the plan is dominated (§10) and never offered or taken. No implemented card has a {C} symbol in a
/// cost, so colorless mana left floating is never worth more than the source's own mana.
// Inline in each copy of [`walk`], as it was in the one walk before there were two: called
// apart, it costs the rollout benchmark 1M instructions more.
#[allow(clippy::inline_always)]
#[inline(always)]
fn wasteful<L: Layout, const MEMORY: bool>(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    total: u64,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    plan: &mut Plan<L>,
) -> Result<bool, Full> {
    (0..sources.classes().len()).try_fold(false, |found, i| {
        if found || plan.taps[i] == 0 {
            return Ok(found);
        }
        plan.taps[i] -= 1;
        let fewer = complete::<L, MEMORY>(cost, total, pool, sources, plan)?.is_some();
        plan.taps[i] += 1;
        Ok(fewer)
    })
}

pub(super) fn lowest_kind(kinds: u8) -> usize {
    usize::try_from(kinds.trailing_zeros()).expect("a bit in a u8")
}

/// Offers the plain plan `p` to [`plans`]' list `out`. A plan of the same outcome as one
/// listed replaces it only by keeping more later costs payable, which `rate` measures.
/// Plans of one outcome leave the same mana floating, sacrifice as many sources and, where a
/// source is costly, cost as much ([`Sources::price`]);
/// with `MEMORY` (a payment that can spend mana that remembers), they also spend the same
/// such mana and give the spell the same rider ([`Sources::outcome`]); with `COLORS` (a payment
/// for a spell that reads the colors spent), they spend the same colors. Returns whether `out`
/// is full.
fn offer<L: Layout, const MEMORY: bool, const COLORS: bool>(
    sources: &Sources<L>,
    out: &mut RankedPlans<L>,
    outcomes: &mut L::Queue<u16, 64>,
    rate: &mut impl FnMut(PlanRef<'_, L>) -> Rating,
    p: &Plan<L>,
) -> bool {
    // The sacrifice count fits below the high bit because Large has 1,024 object slots.
    // Use the high bit for the rider so cached outcomes stay two bytes apiece.
    let rider = u16::from(MEMORY && sources.rides(PlanRef::plain(p))) << 15;
    // The colors a plan for a spell that reads them spends go in the five bits below it.
    let colors = if COLORS {
        u16::from(p.colors & colors::COLORS) << 10
    } else {
        0
    };
    let outcome = sources.sacrificed(PlanRef::plain(p)) | colors | rider;
    let found = out
        .plans()
        .entries
        .iter()
        .zip(outcomes.iter())
        .position(|(q, &cached)| {
            q.left == p.left
                && cached == outcome
                && (!MEMORY || q.remembered == p.remembered)
                && (sources.costly.is_none() || same_price(sources, p, q))
        });
    match found {
        // The first plan of a remainder taps the least flexible sources; a later one
        // replaces it only by keeping more costs payable.
        Some(i) => {
            let first = out.rating(i, rate);
            if first.saturated {
                return false;
            }
            let candidate = rate(PlanRef::plain(p));
            if candidate.value > first.value {
                out.replace_plain(i, p.clone(), candidate);
            }
            false
        }
        None => out.push_plain(p.clone()).is_err() || outcomes.push(outcome).is_err(),
    }
}

/// Offers each plan [`each_plan`] finds that `accepted` takes once for each set of colors its
/// mana can pay `cost` with ([`super::colors`]), for a spell that reads the number of colors
/// spent: two plans tapping the same sources are two choices when one spends more colors.
/// Returns whether `out` is full. Out of line: only a game with such a spell searches this way.
#[cold]
#[inline(never)]
fn offer_colors<L: Layout>(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    out: &mut RankedPlans<L>,
    outcomes: &mut L::Queue<u16, 64>,
    rate: &mut impl FnMut(PlanRef<'_, L>) -> Rating,
    mut accepted: impl FnMut(PlanRef<'_, L>) -> bool,
) -> Result<bool, Full> {
    let mut full = false;
    let mut failed = false;
    each_plan(cost, pool, sources, &mut |p| {
        if !accepted(PlanRef::plain(p)) {
            return true;
        }
        let Ok(choices) = super::pay::color_choices(sources, cost, p) else {
            failed = true;
            return false;
        };
        let mut colored = p.clone();
        for set in (0..32_u8).filter(|&set| choices & (1 << set) != 0) {
            colored.colors = colors::CHOSEN | set;
            full |= if sources.has_memory() {
                offer::<L, true, true>(sources, out, outcomes, rate, &colored)
            } else {
                offer::<L, false, true>(sources, out, outcomes, rate, &colored)
            };
        }
        !full
    })?;
    if failed { Err(Full::here()) } else { Ok(full) }
}

/// The plans a payment of `cost` for what `paying` is for offers, at most one per distinct
/// floating remainder, number of sources sacrificed and restricted mana spent
/// ([`Sources::outcome`]), in order of the fewest sacrificed, then the least mana left
/// floating. Sacrificing a source is a plan's own outcome (§10), but almost always a waste:
/// a plan that sacrifices more is offered only when it keeps strictly more later costs payable
/// than every plan sacrificing fewer. Under [`crate::profile::Payment::Greedy`] it is the
/// first plan in greedy order of those sacrificing the fewest, alone.
///
/// The human's payment ([`crate::Profile::taps_mana`]) offers the same plans, each tapping
/// the sources [`looking_ahead`] picks.
#[allow(clippy::too_many_arguments)]
pub fn plans<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    exclude: Bitboard<L::Slot>,
    greedy: bool,
    paying: Paying<L>,
) -> Result<Plans<L>, Full> {
    plans_accepting::<L, false, false>(s, t, sink, player, cost, exclude, greedy, paying, |_, _| {
        Ok(true)
    })
}

/// Discards a plan that consumes permanents needed for the rest of the casting cost
/// before scoring or deduplicating it. The validator receives the original classes so it
/// can replay plans on a copy without scanning the sources again. With `CHECK_ALL`, even plans
/// that consume no sources can change the rules for spending the mana.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(crate) fn plans_accepting<L: Layout, const CHECK: bool, const CHECK_ALL: bool>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    exclude: Bitboard<L::Slot>,
    greedy: bool,
    paying: Paying<L>,
    mut accept: impl FnMut(&Sources<L>, PlanRef<'_, L>) -> Result<bool, Full>,
) -> Result<Plans<L>, Full> {
    sink.work.solver_runs += 1;
    let sources = Sources::of(s, t, player, exclude, paying)?;
    let failed = Cell::new(false);
    let mut accepted = |p: PlanRef<'_, L>| {
        if !CHECK_ALL && (!CHECK || sources.sacrificed(p) == 0) {
            return true;
        }
        if let Ok(allowed) = accept(&sources, p) {
            allowed
        } else {
            failed.set(true);
            false
        }
    };
    let pool = s.player(player).mana().amounts();
    let rich = t.can_either(Capability::PricedMana, Capability::ManaChanges);
    // Whether `accepted` reads a plan only by how many sources it sacrifices, its outcome's
    // part. Asked only on the rich path, which a game without its cards never takes.
    let by_outcome = || !CHECK_ALL && (!CHECK || !sources.has_consumed);
    // A spell that reads the colors spent offers a plan for each set of colors: a greedy
    // payment takes the first of them, the most colors.
    let colors = paying.reads_colors();
    if greedy && !colors {
        let mut best: Option<((bool, u16, u16), Plan<L>)> = None;
        let mut weighed = 0;
        each_plan(cost, pool, &sources, &mut |p| {
            // The fewest costly sources, then the fewest sacrificed.
            let (lethal, costly) = sources.price(PlanRef::plain(p));
            let key = (lethal, costly, sources.sacrificed(PlanRef::plain(p)));
            // A plan no better than the best cannot replace it: weigh it without `accepted`.
            let better = best.as_ref().is_none_or(|&(fewest, _)| key < fewest);
            if better && !accepted(PlanRef::plain(p)) {
                return true;
            }
            if better {
                best = Some((key, p.clone()));
            }
            weighed += 1;
            key != (false, 0, 0) && weighed < MOST_PLANS_WEIGHED
        })?;
        if failed.get() {
            return Err(Full::here());
        }
        let mut out = Plans::<L>::default();
        if let Some((_, p)) = best {
            out.entries.push(p)?;
        } else if rich {
            let mut ranked = RankedPlans::<L>::default();
            super::rich::plans(
                s,
                t,
                sink,
                (player, cost, exclude, paying),
                (true, by_outcome()),
                &mut accepted,
                &sources,
                &mut ranked,
            )?;
            out = ranked.into_plans();
        }
        return (!failed.get()).then_some(out).ok_or(Full::here());
    }
    let max_outcomes = if !colors
        && pool == [L::Mana::ZERO; KINDS]
        && !sources.has_consumed
        && !sources.has_several()
        && sources.remembered().is_empty()
        && sources.extras.is_empty()
    {
        Some(if sources.has_memory() && sources.has_rider() {
            2
        } else {
            1
        })
    } else {
        None
    };
    let rem_mana = max_outcomes.map(|_| {
        let unique: u64 = sources
            .classes()
            .iter()
            .filter(|c| !c.is_twin())
            .map(|c| u64::from(c.count()))
            .sum();
        // Heuristic upper bound on remaining single-mana sources; floors at 0.
        unique.saturating_sub(cost.total(0))
    });
    // Scores decide only between plans of one remainder and number sacrificed.
    let mut later: Option<L::Queue<Later<L>, 32>> = None;
    let mut memo = super::rich::PaysMemo::new();
    let mut rate = |p: PlanRef<'_, L>| {
        let later = later.get_or_insert_with(|| {
            let mut l = later_costs(s, t, player);
            if let Some(rem) = rem_mana {
                l.retain(|item| item.cost.total(0) <= rem);
            }
            l
        });
        let slice = later.as_slice();
        let value = still_payable(&sources, p, slice, &mut memo);
        Rating {
            value,
            saturated: value.1 == slice.len(),
        }
    };
    let mut out = RankedPlans::<L>::default();
    let mut outcomes: L::Queue<u16, 64> = Default::default();
    let mut full = false;
    let mut weighed = 0;
    // Two searches: a payment that can spend no mana that remembers skips testing for it.
    if colors {
        full = offer_colors(
            cost,
            pool,
            &sources,
            &mut out,
            &mut outcomes,
            &mut rate,
            &mut accepted,
        )?;
    } else if sources.has_memory() {
        each_plan(cost, pool, &sources, &mut |p| {
            if accepted(PlanRef::plain(p)) {
                full |= offer::<L, true, false>(&sources, &mut out, &mut outcomes, &mut rate, p);
                if max_outcomes == Some(out.plans().len()) && out.plain_ratings_saturated(&mut rate)
                {
                    return false;
                }
                weighed += 1;
            }
            !full && weighed < MOST_PLANS_WEIGHED
        })?;
    } else {
        each_plan(cost, pool, &sources, &mut |p| {
            if accepted(PlanRef::plain(p)) {
                full |= offer::<L, false, false>(&sources, &mut out, &mut outcomes, &mut rate, p);
                if max_outcomes == Some(out.plans().len()) && out.plain_ratings_saturated(&mut rate)
                {
                    return false;
                }
                weighed += 1;
            }
            !full && weighed < MOST_PLANS_WEIGHED
        })?;
    }
    if full || failed.get() {
        return Err(Full::here());
    }
    if rich {
        super::rich::plans(
            s,
            t,
            sink,
            (player, cost, exclude, paying),
            (false, by_outcome()),
            &mut accepted,
            &sources,
            &mut out,
        )?;
        if failed.get() {
            return Err(Full::here());
        }
    }
    // A plan is dominated only by one sacrificing fewer.
    let dominated = if sources.has_consumed && {
        let mut plans = out.plans().iter();
        plans.next().is_some_and(|first| {
            let count = sources.sacrificed(first);
            plans.any(|p| sources.sacrificed(p) != count)
        })
    } {
        out.rate_all(&mut rate);
        let mut dominated: L::Queue<bool, 64> = Default::default();
        for (p, rating) in out.rated() {
            let sacrificed = sources.sacrificed(p);
            dominated.push(out.rated().any(|(q, other)| {
                sources.sacrificed(q) < sacrificed && other.value >= rating.value
            }))?;
        }
        Some(dominated)
    } else {
        None
    };
    let mut kept = out.into_plans();
    if let Some(dominated) = dominated {
        let mut keep = dominated.iter();
        kept.entries.retain(|_| !*keep.next().expect("rated"));
    }
    if sources.costly.is_some() {
        drop_costlier(&sources, &mut kept);
    }
    // Only a pool can leave mana floating that a source would make again: a source's own
    // leftover mana is `wasteful`'s.
    if kept.len() > 1 && pool.iter().any(|n| !n.is_zero()) {
        let all = kept.entries.clone();
        kept.entries
            .retain(|p| !all.iter().any(|q| floats_for_nothing(&sources, p, q)));
    }
    let floating = |p: &Plan<L>| sum_mana(p.left);
    let sequences = &kept.sequences;
    if sources.has_memory() {
        // A rider first among plans alike but for it: the spell gets it at no cost but the
        // restricted mana.
        kept.entries.as_mut_slice().sort_by_key(|p| {
            let p = PlanRef::resolve(p, sequences);
            let rides = !sources.rides(p);
            (
                sources.sacrificed(p),
                floating(p.plan),
                p.left,
                rides,
                p.remembered,
            )
        });
    } else {
        kept.entries.as_mut_slice().sort_by_key(|p| {
            let sacrificed = sources.sacrificed(PlanRef::resolve(p, sequences));
            (sacrificed, floating(p), p.left)
        });
    }
    if sources.costly.is_some() {
        costliest_last(&sources, &mut kept);
    }
    if colors {
        // More colors first, which is what a player paying for converge mostly wants.
        let slice = kept.entries.as_mut_slice();
        slice.sort_by_key(|p| std::cmp::Reverse((p.colors & colors::COLORS).count_ones()));
        while greedy && kept.entries.len() > 1 {
            kept.entries.pop();
        }
    }
    if s.profile().taps_mana == Some(player) {
        looking_ahead(s, t, player, cost, &sources, &mut kept, accepted)?;
        if failed.get() {
            return Err(Full::here());
        }
    }
    Ok(kept)
}
