//! Candidate values for `DecisionKind::X` (see [CR 601.2b]), with compact canonical options
//! when a `Large` state can pay more than 63 for X.
//!
//! Implements: none. Enumerates legal X choices for `casting::steps`.
//!
//! [CR 601.2b]: https://yawgatog.com/resources/magic-rules/#R6012b

use vellum_kernel::Number as _;

use crate::card::Face;
use crate::continuous::rule_change;
use crate::continuous::spell_cost::SpellCosts;
use crate::decision::{OPTIONS, Opt};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::state::{Casting, StackItem, State};
use crate::table::{Capability, GameTable};

use super::costs::{Payability, total_cost, x_range_start};
use super::graveyard;
use super::steps::top;

/// Upper bound for X search in `Large`, matching `Large::ManaSupply`'s `i64::MAX` cap.
const MAX_X_CAP: u64 = i64::MAX as u64;

/// The X values the payment can still cover, from the least allowed, counting the creatures
/// and artifacts convoke and improvise may tap.
///
/// When a `Large` state can pay more than 63 for X, emits a compact canonical set of at most
/// 64 values (`0..=32`, powers of 2 / powers of 10 up to `max_x`, `max_x / 2`, and `max_x`)
/// so neither search nor preview enumerates every integer up to `max_x`.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
pub(super) fn x_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let entry = top(s);
    let least = u64::from(match entry.item {
        StackItem::Spell {
            card, face, costs, ..
        } => x_range_start(t.def(card).face(face), costs, c.free()).unwrap_or(0),
        StackItem::Activated { .. } | StackItem::Triggered { .. } => 0,
    });
    let payability = Payability::of(s, t, entry);
    let can_pay = |x: u64| -> Result<bool, Full> {
        if c.from_graveyard_permission()
            && let StackItem::Spell { card, face, .. } = entry.item
            && graveyard::permitter(
                s,
                t,
                c.player,
                t.def(card).face(face),
                u8::try_from(x).unwrap_or(u8::MAX),
            )
            .is_none()
        {
            return Ok(false);
        }
        let Some(x_count) = L::Count::try_from_u64(x) else {
            return Ok(false);
        };
        let mut probe = entry.clone();
        probe.x = x_count;
        let Ok(cost) = total_cost(s, t, &probe, c) else {
            return Ok(false);
        };
        payability.covers(s, t, c, entry, cost)
    };

    if t.rules_can_change_x_options()
        && let StackItem::Spell { card, face, .. } = entry.item
    {
        return x_options_under_rules(s, t, c, t.def(card).face(face), least, can_pay);
    }
    affordable_x_options::<L>(least, can_pay)
}

/// The rules that can lower costs or restrict the chosen X are read only in games with
/// cards that make such rules. The ordinary search still makes one table check.
#[cold]
#[inline(never)]
fn x_options_under_rules<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    face: &Face,
    least: u64,
    can_pay: impl Fn(u64) -> Result<bool, Full>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let last_drop = SpellCosts::of(s, t, c.player)
        .last_x_cost_drop(t, face)
        .filter(|&last| last > least);
    let cast_probe = rule_change::CastProbe::new();
    let dynamic_limit = t.can(Capability::DynamicCastLimit);
    let legal_and_payable = |x| {
        if dynamic_limit && rule_change::prohibits_cast_at_x(s, t, c.player, face, x, &cast_probe) {
            return Ok(false);
        }
        can_pay(x)
    };
    if let Some(last_drop) = last_drop {
        return x_options_with_cost_drops::<L>(least, last_drop, legal_and_payable);
    }
    affordable_x_options::<L>(least, legal_and_payable)
}

#[inline]
fn affordable_x_options<L: Layout>(
    least: u64,
    can_pay: impl Fn(u64) -> Result<bool, Full>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let limit = least
        .saturating_add(OPTIONS as u64)
        .min(u64::from(u8::MAX) + 1);
    for x in least..limit {
        if !can_pay(x)? {
            return Ok(out);
        }
        out.push(Opt::Number(
            L::Count::try_from_u64(x).expect("bounded by layout"),
        ))?;
    }
    if std::mem::size_of::<L::Count>() == 1 || !can_pay(limit)? {
        return Ok(out);
    }

    let max_x = find_max_x(limit, can_pay)?;
    let mut compact: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for x in canonical_x_values(least, max_x) {
        compact.push(Opt::Number(
            L::Count::try_from_u64(x).expect("bounded by Large::Count"),
        ))?;
    }
    Ok(compact)
}

/// Search through any possible cost decreases, then use the monotone tail.
#[cold]
#[inline(never)]
fn x_options_with_cost_drops<L: Layout>(
    least: u64,
    last_drop: u64,
    mut can_pay: impl FnMut(u64) -> Result<bool, Full>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let small = std::mem::size_of::<L::Count>() == 1;
    let end = if small {
        last_drop.min(u64::from(u8::MAX))
    } else {
        last_drop
    };
    let mut payable = Vec::new();
    for x in least..=end {
        if can_pay(x)? {
            payable.push(x);
        }
    }

    let mut max_x = payable.last().copied();
    if max_x == Some(end) {
        let cap = if small { u64::from(u8::MAX) } else { MAX_X_CAP };
        for x in end + 1..=cap.min(end + OPTIONS as u64) {
            if !can_pay(x)? {
                break;
            }
            payable.push(x);
        }
        max_x = payable.last().copied();
        if !small && max_x == Some(end + OPTIONS as u64) {
            max_x = Some(find_max_x(end + OPTIONS as u64, &mut can_pay)?);
        }
    }

    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    if let Some(max_x) = max_x {
        let first = payable[0];
        if payable.len() > OPTIONS || payable.last().copied() != Some(max_x) {
            payable = canonical_x_values(first, max_x);
            let mut legal = Vec::with_capacity(payable.len());
            for x in payable {
                if can_pay(x)? {
                    legal.push(x);
                }
            }
            payable = legal;
        }
        for x in payable {
            out.push(Opt::Number(
                L::Count::try_from_u64(x).expect("bounded by layout"),
            ))?;
        }
    }
    Ok(out)
}

/// Finds the largest payable `x >= known_ok` via exponential search followed by binary search.
fn find_max_x(
    known_ok: u64,
    mut can_pay: impl FnMut(u64) -> Result<bool, Full>,
) -> Result<u64, Full> {
    let mut lo = known_ok;
    let mut step = 64u64;
    let mut hi = loop {
        let next = lo.saturating_add(step).min(MAX_X_CAP);
        if next == lo {
            return Ok(lo);
        }
        if !can_pay(next)? {
            break next;
        }
        lo = next;
        if lo == MAX_X_CAP {
            return Ok(lo);
        }
        step = step.saturating_mul(2);
    };
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if can_pay(mid)? {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(lo)
}

/// Compact sorted canonical set of at most `OPTIONS` (64) X values in `least..=max_x`:
/// `least..=32`, powers of 10 and powers of 2 up to `max_x`, `max_x / 2`, and `max_x`.
fn canonical_x_values(least: u64, max_x: u64) -> Vec<u64> {
    debug_assert!(max_x >= least);
    let mut values = Vec::with_capacity(OPTIONS);
    let small_end = 32u64.min(max_x);
    if least <= small_end {
        values.extend(least..=small_end);
    } else {
        values.push(least);
    }
    let mut p10 = 100u64;
    while p10 < max_x {
        if p10 > small_end && p10 > least {
            values.push(p10);
        }
        let Some(next) = p10.checked_mul(10) else {
            break;
        };
        p10 = next;
    }
    let half = max_x / 2;
    if half > least && half < max_x {
        values.push(half);
    }
    if max_x > least {
        values.push(max_x);
    }
    values.sort_unstable();
    values.dedup();

    let mut pow2 = Vec::new();
    let mut p2 = 64u64;
    while p2 < max_x {
        if p2 > small_end && p2 > least && values.binary_search(&p2).is_err() {
            pow2.push(p2);
        }
        let Some(next) = p2.checked_mul(2) else {
            break;
        };
        p2 = next;
    }
    let room = OPTIONS.saturating_sub(values.len());
    if pow2.len() <= room {
        values.extend(pow2);
    } else if room > 0 {
        for i in 0..room {
            let idx = i * pow2.len() / room;
            values.push(pow2[idx]);
        }
    }
    values.sort_unstable();
    values.dedup();
    debug_assert!(values.len() <= OPTIONS);
    values
}

#[cfg(test)]
mod tests {
    use super::canonical_x_values;
    use crate::decision::OPTIONS;

    #[test]
    fn canonical_x_for_one_million_is_compact_and_complete() {
        let vals = canonical_x_values(0, 1_000_000);
        assert!(vals.len() <= OPTIONS);
        assert!(vals.windows(2).all(|w| w[0] < w[1]));
        for small in 0..=32 {
            assert!(vals.contains(&small));
        }
        for key in [64, 100, 1_000, 10_000, 100_000, 500_000, 1_000_000] {
            assert!(vals.contains(&key), "missing {key}");
        }
    }

    #[test]
    fn canonical_x_at_i64_max_stays_within_options_cap() {
        let max_x = i64::MAX as u64;
        let vals = canonical_x_values(0, max_x);
        assert!(vals.len() <= OPTIONS);
        assert!(vals.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(vals.first(), Some(&0));
        assert!(vals.contains(&(max_x / 2)));
        assert_eq!(vals.last(), Some(&max_x));
    }
}
