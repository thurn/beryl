//! The plans of a payer whose sources include one whose mana ability does more than add mana,
//! as "{T}: Add {C}{C}. This land deals 2 damage to you." does ([`Sources::price`]).
//!
//! Implements: none. Ranks the mana solver's plans by the price of their sources.

use crate::layout::{Layout, Queue};

use super::super::sources::Sources;
use super::{Plan, PlanRef, Plans};

/// Whether plain plans `p` and `q` tap as many costly sources and both or neither would bring
/// their payer to 0 life ([`Sources::price`]): plans that cost different life are different
/// outcomes. Out of line: only a payer with such a source asks.
#[cold]
#[inline(never)]
pub(super) fn same_price<L: Layout>(sources: &Sources<L>, p: &Plan<L>, q: &Plan<L>) -> bool {
    sources.price(PlanRef::plain(p)) == sources.price(PlanRef::plain(q))
}

/// Drops each of `kept` that taps more costly sources ([`Sources::price`]) than another plan,
/// unless that other would bring its payer to 0 life and this one would not: a payment taps a
/// source whose mana ability also deals its controller damage only where the others cannot
/// pay. Out of line: only a payer with such a source plans this way.
#[cold]
#[inline(never)]
pub(super) fn drop_costlier<L: Layout>(sources: &Sources<L>, kept: &mut Plans<L>) {
    let sequences = &kept.sequences;
    let prices: Vec<(bool, u16)> = (kept.entries.iter())
        .map(|p| sources.price(PlanRef::resolve(p, sequences)))
        .collect();
    let mut each = prices.iter();
    kept.entries.retain(|_| {
        let &(lethal, taps) = each.next().expect("a price for each plan");
        !prices
            .iter()
            .any(|&(other_lethal, fewer)| fewer < taps && other_lethal <= lethal)
    });
}

/// Orders `kept` so that a plan that would bring its payer to 0 life comes last, after the
/// others by the number of costly sources they tap ([`Sources::price`]): a human's Auto Pay
/// proposes the first. The sort is stable, so plans of one price keep their order.
#[cold]
#[inline(never)]
pub(super) fn costliest_last<L: Layout>(sources: &Sources<L>, kept: &mut Plans<L>) {
    let sequences = &kept.sequences;
    (kept.entries.as_mut_slice()).sort_by_key(|p| sources.price(PlanRef::resolve(p, sequences)));
}
