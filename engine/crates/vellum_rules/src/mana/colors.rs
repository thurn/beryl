//! The colors a payment's mana can be spent as, for a spell that reads the number of colors of
//! mana spent to cast it (`Amount::ColorsSpent`): Prismatic Ending, Radiant Flames, Painful
//! Truths.
//!
//! Implements: none. Lists the colors a payment can spend, for the solver to offer.
//!
//! A source that makes one of several colors makes the one its controller chooses as they
//! activate it, and only white, blue, black, red and green are colors (see CR 106.1a). For any
//! other spell the colors don't matter, so the solver offers one plan for the sources
//! it taps. For a spell that reads them, it offers one for each set of colors those sources
//! could pay the cost with ([`choices`]), and the payment spends each source's mana as one such
//! set says ([`assign`]).

use std::collections::BTreeMap;
use vellum_card::mana::SymbolCount;

use vellum_kernel::UnsignedNumber;

use crate::card::ManaCost;

use super::KINDS;

/// The bit of `Plan::colors` that says its colors were chosen, so that a plan spending
/// colorless mana alone (no color bit) is told from one that left the kinds to the payment.
pub(super) const CHOSEN: u8 = 1 << 7;

/// The bits of `Plan::colors` that name colors, one per color in W, U, B, R, G order.
pub(super) const COLORS: u8 = (1 << 5) - 1;

/// Identical units of a payment: `count` units that each produce `n` mana of one kind chosen
/// from `kinds[..kind_count]` (`ManaColor` indices in ascending order).
#[derive(Clone, Copy)]
struct GroupSpec {
    kinds: [usize; KINDS],
    kind_count: usize,
    n: u32,
    count: usize,
}

/// Groups `units` with equal `(kinds, n)` so each group's count is distributed across its kinds
/// as a multiset rather than unit by unit, keeping each group's original unit indices.
fn group_units(units: &[(u8, u32)]) -> Vec<(GroupSpec, Vec<usize>)> {
    let mut by_key: BTreeMap<(u8, u32), Vec<usize>> = BTreeMap::new();
    for (i, &(kinds, n)) in units.iter().enumerate() {
        by_key.entry((kinds, n)).or_default().push(i);
    }
    let mut groups: Vec<(GroupSpec, Vec<usize>)> = by_key
        .into_iter()
        .map(|((mask, n), members)| {
            let mut kinds = [0; KINDS];
            let mut kind_count = 0;
            for k in 0..KINDS {
                if mask & (1 << k) != 0 {
                    kinds[kind_count] = k;
                    kind_count += 1;
                }
            }
            let spec = GroupSpec {
                kinds,
                kind_count,
                n,
                count: members.len(),
            };
            (spec, members)
        })
        .collect();
    // Single-kind groups have one split and add fixed amounts before any branching group runs.
    groups.sort_by_key(|(spec, _)| spec.kind_count);
    groups
}

/// Calls `f` for each way to distribute `remaining` units of `spec` across
/// `spec.kinds[slot..spec.kind_count]`, updating `amounts` and `split` in place and passing the
/// 5-bit color mask of the kinds that received at least one unit. `f` returns `false` to stop.
fn visit_splits(
    spec: &GroupSpec,
    slot: usize,
    remaining: usize,
    colors: u8,
    amounts: &mut [u32; KINDS],
    split: &mut [usize; KINDS],
    f: &mut impl FnMut(u8, &[u32; KINDS], &[usize; KINDS]) -> bool,
) -> bool {
    if spec.kind_count == 0 {
        return true;
    }
    let kind = spec.kinds[slot];
    let prev = amounts[kind];
    if slot + 1 == spec.kind_count {
        let added = spec
            .n
            .saturating_mul(u32::try_from(remaining).unwrap_or(u32::MAX));
        amounts[kind] = prev.saturating_add(added);
        split[slot] = remaining;
        let next_colors = if remaining > 0 && kind < 5 {
            colors | (1 << kind)
        } else {
            colors
        };
        let more = f(next_colors, amounts, split);
        amounts[kind] = prev;
        split[slot] = 0;
        return more;
    }
    for take in 0..=remaining {
        let added = spec
            .n
            .saturating_mul(u32::try_from(take).unwrap_or(u32::MAX));
        amounts[kind] = prev.saturating_add(added);
        split[slot] = take;
        let next_colors = if take > 0 && kind < 5 {
            colors | (1 << kind)
        } else {
            colors
        };
        if !visit_splits(
            spec,
            slot + 1,
            remaining - take,
            next_colors,
            amounts,
            split,
            f,
        ) {
            amounts[kind] = prev;
            split[slot] = 0;
            return false;
        }
    }
    amounts[kind] = prev;
    split[slot] = 0;
    true
}

/// Shifts every 5-bit color mask present in `masks` (bit `m` set for mask `m`) to `m | add`.
fn add_colors(mut masks: u32, add: u8) -> u32 {
    const LOW: [u32; 5] = [
        0x5555_5555,
        0x3333_3333,
        0x0F0F_0F0F,
        0x00FF_00FF,
        0x0000_FFFF,
    ];
    for (bit, &low) in LOW.iter().enumerate() {
        if add & (1 << bit) != 0 {
            masks = ((masks & low) << (1 << bit)) | (masks & !low);
        }
    }
    masks
}

/// Counts recorded by [`choices_with_stats`] for tests that bound the search work.
/// Spend floating mana on every hybrid pair if possible, preferring the first color
/// of each pair. Restore both arrays if the remaining pairs cannot be paid.
pub(super) fn pay_hybrids(
    hybrids: &[(u8, u64)],
    ix: usize,
    left: &mut [u64; KINDS],
    spend: &mut [u64; KINDS],
) -> bool {
    let Some(&(pair, count)) = hybrids.get(ix) else {
        return true;
    };
    let a = pair.trailing_zeros() as usize;
    let b = (pair & !(1 << a)).trailing_zeros() as usize;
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

#[cfg(test)]
pub(crate) struct SearchStats {
    pub(crate) memo_entries: usize,
    pub(crate) leaves: usize,
}

/// Exact memoized search over grouped payment units.
///
/// `memo` maps `(group_index, amounts)` — the amounts already committed by `groups[..group_index]`
/// — to the 32-bit set of 5-bit color masks that `groups[group_index..]` can add while reaching
/// total amounts that pay `cost`.
struct Search<N: UnsignedNumber, S: SymbolCount> {
    cost: ManaCost<N, S>,
    groups: Vec<(GroupSpec, Vec<usize>)>,
    memo: BTreeMap<(usize, [u32; KINDS]), u32>,
    #[cfg(test)]
    leaves: usize,
}

impl<N: UnsignedNumber, S: SymbolCount> Search<N, S> {
    fn new(cost: ManaCost<N, S>, units: &[(u8, u32)]) -> Self {
        Self {
            cost,
            groups: group_units(units),
            memo: BTreeMap::new(),
            #[cfg(test)]
            leaves: 0,
        }
    }

    fn solve(&mut self, index: usize, amounts: [u32; KINDS]) -> u32 {
        if index == self.groups.len() {
            #[cfg(test)]
            {
                self.leaves += 1;
            }
            return u32::from(super::amounts_pay(amounts, self.cost));
        }
        if let Some(&cached) = self.memo.get(&(index, amounts)) {
            return cached;
        }
        let spec = self.groups[index].0;
        let mut found = 0_u32;
        let mut cur = amounts;
        let mut split = [0_usize; KINDS];
        visit_splits(
            &spec,
            0,
            spec.count,
            0,
            &mut cur,
            &mut split,
            &mut |split_colors, next, _| {
                let sub = self.solve(index + 1, *next);
                found |= add_colors(sub, split_colors);
                true
            },
        );
        self.memo.insert((index, amounts), found);
        found
    }

    fn assign(&mut self, unit_count: usize, colors: u8) -> Option<Vec<usize>> {
        if colors >= 32 {
            return None;
        }
        let target = 1_u32 << colors;
        let root = self.solve(0, [0; KINDS]);
        if root & target == 0 {
            return None;
        }
        let mut picks = vec![0; unit_count];
        let mut amounts = [0_u32; KINDS];
        let mut have = 0_u8;
        for index in 0..self.groups.len() {
            let spec = self.groups[index].0;
            let mut cur = amounts;
            let mut split = [0_usize; KINDS];
            let mut chosen: Option<(u8, [u32; KINDS], [usize; KINDS])> = None;
            visit_splits(
                &spec,
                0,
                spec.count,
                0,
                &mut cur,
                &mut split,
                &mut |split_colors, next, s| {
                    if split_colors & !colors != 0 {
                        return true;
                    }
                    let next_have = have | split_colors;
                    let sub = if index + 1 == self.groups.len() {
                        u32::from(super::amounts_pay(*next, self.cost))
                    } else {
                        self.memo[&(index + 1, *next)]
                    };
                    if add_colors(sub, next_have) & target != 0 {
                        chosen = Some((next_have, *next, *s));
                        return false;
                    }
                    true
                },
            );
            let (next_have, next_amounts, chosen_split) =
                chosen.expect("memo guaranteed a split reaching the target colors");
            let mut members = self.groups[index].1.iter().copied();
            for (&kind, &count) in spec.kinds[..spec.kind_count]
                .iter()
                .zip(chosen_split.iter())
            {
                for _ in 0..count {
                    let unit_index = members
                        .next()
                        .expect("split counts sum to the group's size");
                    picks[unit_index] = kind;
                }
            }
            have = next_have;
            amounts = next_amounts;
        }
        Some(picks)
    }
}

/// Each set of colors `units` can pay `cost` with, as a bit per set: bit `c` for the colors
/// `c`, a bit per color.
pub(super) fn choices(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    units: &[(u8, u32)],
) -> u32 {
    Search::new(cost, units).solve(0, [0; KINDS])
}

/// [`choices`] together with the memo and leaf counts from the search, for tests.
#[cfg(test)]
pub(crate) fn choices_with_stats(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    units: &[(u8, u32)],
) -> (u32, SearchStats) {
    let mut search = Search::new(cost, units);
    let found = search.solve(0, [0; KINDS]);
    let stats = SearchStats {
        memo_entries: search.memo.len(),
        leaves: search.leaves,
    };
    (found, stats)
}

/// The kind each of `units` is spent as to pay `cost` with exactly the colors `colors`, if
/// they can be.
pub(crate) fn assign(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    units: &[(u8, u32)],
    colors: u8,
) -> Option<Vec<usize>> {
    Search::new(cost, units).assign(units.len(), colors)
}

#[cfg(test)]
mod tests {
    use super::super::amounts_pay;
    use super::{assign, choices_with_stats};

    /// One source that makes W or B followed by six sources that each make W, U, R or G has 4^6
    /// leaves under unit-by-unit search with unit 0 as W, so a fixed leaf cutoff misses B and
    /// WUBRG. The grouped memoized search offers the five-color plan and spends all five colors.
    #[test]
    fn five_color_plan_is_found_with_many_multicolor_sources() {
        const WB: u8 = (1 << 0) | (1 << 2);
        const WURG: u8 = (1 << 0) | (1 << 1) | (1 << 3) | (1 << 4);
        const WUBRG: u8 = (1 << 5) - 1;

        let cost = vellum_card::mana("{6}{W}");
        let units = [
            (WB, 1),
            (WURG, 1),
            (WURG, 1),
            (WURG, 1),
            (WURG, 1),
            (WURG, 1),
            (WURG, 1),
        ];
        let (choices, _) = choices_with_stats(cost, &units);
        assert_ne!(choices & (1 << WUBRG), 0, "WUBRG must be offered");
        let picks = assign(cost, &units, WUBRG).expect("WUBRG must be assignable");
        assert_eq!(picks.len(), units.len());
        let mut amounts = [0_u32; 6];
        let mut mask = 0_u8;
        for (&(allowed, n), &kind) in units.iter().zip(picks.iter()) {
            assert_ne!(allowed & (1 << kind), 0);
            amounts[kind] += n;
            if kind < 5 {
                mask |= 1 << kind;
            }
        }
        assert_eq!(mask, WUBRG);
        assert!(amounts_pay(amounts, cost));
    }

    /// Seven sources that each make any color reach every non-empty color mask compatible with
    /// the cost, and grouping identical units keeps the search bounded by multiset splits
    /// (C(11, 4) = 330 leaves and 1 memo entry) instead of 5^7 = 78,125 unit-by-unit leaves.
    #[test]
    fn seven_any_color_sources_reach_every_mask_in_few_steps() {
        const ALL_FIVE: u8 = (1 << 5) - 1;
        let units = [(ALL_FIVE, 1); 7];

        // Cost {6}{W}: every 5-bit mask containing W (bit 0) is reachable (16 masks).
        let cost_w = vellum_card::mana("{6}{W}");
        let expected_w: u32 = (1_u8..32)
            .filter(|m| m & 1 != 0)
            .fold(0, |acc, m| acc | (1 << m));
        let (choices_w, stats_w) = choices_with_stats(cost_w, &units);
        assert_eq!(choices_w, expected_w);
        assert_eq!(stats_w.memo_entries, 1);
        assert_eq!(stats_w.leaves, 330);

        // Cost {7}: every non-empty 5-bit mask is reachable (31 masks).
        let cost_generic = vellum_card::mana("{7}");
        let expected_generic: u32 = u32::MAX ^ 1;
        let (choices_generic, stats_generic) = choices_with_stats(cost_generic, &units);
        assert_eq!(choices_generic, expected_generic);
        assert_eq!(stats_generic.memo_entries, 1);
        assert_eq!(stats_generic.leaves, 330);

        for mask in 1_u8..32 {
            let picks = assign(cost_generic, &units, mask)
                .expect("every non-empty mask must be assignable");
            assert_eq!(picks.len(), 7);
            let mut amounts = [0_u32; 6];
            let mut got_mask = 0_u8;
            for &kind in &picks {
                assert!(kind < 5);
                amounts[kind] += 1;
                got_mask |= 1 << kind;
            }
            assert_eq!(got_mask, mask);
            assert!(amounts_pay(amounts, cost_generic));
        }
    }
}
