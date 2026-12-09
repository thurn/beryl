//! Fast O(colors) payment planning for large floating mana pools in [`crate::layout::Large`].
//!
//! Implements: none. Plans payments from large floating mana pools without enumerating `0..=held`.

use super::colors::pay_hybrids;
use vellum_card::mana::{HybridCounts as _, SymbolCount};
use vellum_card::{Hybrid, ManaCost};
use vellum_kernel::{Number as _, UnsignedNumber};

use crate::fixed::Full;
use crate::layout::Layout;

use super::KINDS;
use super::solver::Plan;
use super::sources::Sources;

/// Whether a payment should use the O(colors) big-pool path instead of enumerating `0..=held`
/// across floating mana colors. Constant-folds to `false` in `Small`.
#[inline]
pub(super) fn should_use<L: Layout>(pool_sum: u64, total: u64) -> bool {
    std::mem::size_of::<L::Mana>() > 1 && total > 0 && pool_sum > 64
}

/// Plans payments of `cost` from a large floating `pool` and `sources` in O(colors) for the
/// floating pool portion: pays exact colored/colorless and hybrid symbols from matching colors
/// first, then draws generic cost from surplus floating colors in deterministic color order.
///
/// If the floating pool alone pays `cost`, emits that single plan directly. Otherwise delegates
/// only the unsatisfied remainder of `cost` to the plain solver and merges the pre-spent floating
/// mana back into each plan.
#[cold]
#[inline(never)]
pub(super) fn each_plan<L: Layout>(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    f: &mut dyn FnMut(&Plan<L>) -> bool,
) -> Result<(), Full> {
    let mut left = pool.map(UnsignedNumber::to_u64);
    let mut spend = [0u64; KINDS];
    let mut remaining = cost.map_generic(|_| 0u64);

    // 1. Pay exact colored and colorless symbols from matching floating mana first.
    for (k, &need) in cost.symbols.iter().enumerate() {
        let need_u64 = Into::<u64>::into(need);
        let take = left[k].min(need_u64);
        left[k] -= take;
        spend[k] += take;
        remaining.symbols[k] = (need_u64 - take)
            .try_into()
            .ok()
            .expect("no wider than the original count");
    }

    // 2. Pay hybrid symbols from remaining floating mana if all of them can be covered.
    let rem_hybrid = if cost.hybrid.is_empty() {
        Default::default()
    } else {
        let mut hybrids = [(0u8, 0u64); Hybrid::PAIRS.len()];
        let mut count = 0;
        for pair in cost.hybrid.pairs() {
            hybrids[count] = pair;
            count += 1;
        }
        let mut try_left = left;
        let mut try_spend = spend;
        if pay_hybrids(&hybrids[..count], 0, &mut try_left, &mut try_spend) {
            left = try_left;
            spend = try_spend;
            Default::default()
        } else {
            cost.hybrid
        }
    };

    // Reserve enough floating mana of each hybrid color so the fallback solver can use it
    // toward unsatisfied hybrid symbols before spending surplus on generic mana.
    let mut reserve = [0u64; KINDS];
    if !rem_hybrid.is_empty() {
        for (pair, count) in rem_hybrid.pairs() {
            let a = pair.trailing_zeros() as usize;
            let b = (pair & !(1 << a)).trailing_zeros() as usize;
            reserve[a] = reserve[a].saturating_add(count);
            reserve[b] = reserve[b].saturating_add(count);
        }
    }

    // 3. Draw generic cost from unreserved surplus floating mana in deterministic color order.
    let mut rem_generic = cost.generic.to_u64();
    for k in 0..KINDS {
        if rem_generic == 0 {
            break;
        }
        let avail = left[k].saturating_sub(reserve[k]);
        let take = avail.min(rem_generic);
        left[k] -= take;
        spend[k] += take;
        rem_generic -= take;
    }

    // Fast path: floating pool alone covers the entire cost.
    if rem_generic == 0
        && remaining.symbols.iter().all(|&n| Into::<u64>::into(n) == 0)
        && rem_hybrid.is_empty()
    {
        let mut plan = Plan::<L>::default();
        for k in 0..KINDS {
            plan.spend[k] = L::Mana::try_from_u64(spend[k]).expect("bounded by pool");
            plan.left[k] = L::Mana::try_from_u64(left[k]).expect("bounded by pool");
        }
        f(&plan);
        return Ok(());
    }

    // Fallback: delegate only the unsatisfied remainder (and any tiny hybrid reserve) to the
    // plain solver, then merge `spend` and `held_back` back into each resulting plan.
    remaining.generic = rem_generic;
    remaining.hybrid = rem_hybrid;
    let mut sub_pool = [L::Mana::ZERO; KINDS];
    let mut held_back = [L::Mana::ZERO; KINDS];
    let mut pre_spend = [L::Mana::ZERO; KINDS];
    for k in 0..KINDS {
        let sub = left[k].min(reserve[k]);
        sub_pool[k] = L::Mana::try_from_u64(sub).expect("bounded by pool");
        held_back[k] = L::Mana::try_from_u64(left[k] - sub).expect("bounded by pool");
        pre_spend[k] = L::Mana::try_from_u64(spend[k]).expect("bounded by pool");
    }
    let mut overflowed = false;
    super::solver::each_plan_plain(remaining, sub_pool, sources, &mut |sub| {
        let mut merged = sub.clone();
        for k in 0..KINDS {
            let Some(total_spend) = merged.spend[k].checked_add(pre_spend[k]) else {
                overflowed = true;
                return false;
            };
            let Some(rem) = merged.left[k].checked_add(held_back[k]) else {
                overflowed = true;
                return false;
            };
            merged.spend[k] = total_spend;
            merged.left[k] = rem;
        }
        f(&merged)
    })?;
    if overflowed {
        Err(Full::here())
    } else {
        Ok(())
    }
}
