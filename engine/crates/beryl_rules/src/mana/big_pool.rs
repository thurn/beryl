//! Fast O(colors) payment planning for large floating mana pools in [`crate::layout::Large`].
//!
//! Implements: none. Plans payments from large floating mana pools without enumerating `0..=held`.

use beryl_card::{Hybrid, ManaCost};
use beryl_kernel::{Number as _, UnsignedNumber};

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
    cost: ManaCost<impl UnsignedNumber>,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    f: &mut dyn FnMut(&Plan<L>) -> bool,
) -> Result<(), Full> {
    let mut left = pool.map(UnsignedNumber::to_u64);
    let mut spend = [0u64; KINDS];
    let mut rem_symbols = [0u8; KINDS];

    // 1. Pay exact colored and colorless symbols from matching floating mana first.
    for (k, &need) in cost.symbols.iter().enumerate() {
        let need_u64 = u64::from(need);
        let take = left[k].min(need_u64);
        left[k] -= take;
        spend[k] += take;
        rem_symbols[k] = need - u8::try_from(take).expect("bounded by u8 symbol count");
    }

    // 2. Pay hybrid symbols from remaining floating mana if all of them can be covered.
    let rem_hybrid = if cost.hybrid.is_empty() {
        Hybrid::NONE
    } else {
        let mut hybrids = [(0u8, 0u8); Hybrid::PAIRS.len()];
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
            Hybrid::NONE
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
            let count = u64::from(count);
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
    if rem_generic == 0 && rem_symbols == [0; KINDS] && rem_hybrid.is_empty() {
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
    let rem_cost = ManaCost {
        generic: rem_generic,
        symbols: rem_symbols,
        x: 0,
        hybrid: rem_hybrid,
    };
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
    super::solver::each_plan_plain(rem_cost, sub_pool, sources, &mut |sub| {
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

fn pay_hybrids(
    hybrids: &[(u8, u8)],
    ix: usize,
    left: &mut [u64; KINDS],
    spend: &mut [u64; KINDS],
) -> bool {
    let Some(&(pair, count)) = hybrids.get(ix) else {
        return true;
    };
    let a = pair.trailing_zeros() as usize;
    let b = (pair & !(1 << a)).trailing_zeros() as usize;
    let count = u64::from(count);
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
