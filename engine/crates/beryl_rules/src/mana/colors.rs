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

use beryl_kernel::UnsignedNumber;

use crate::card::ManaCost;

use super::KINDS;

/// The bit of `Plan::colors` that says its colors were chosen, so that a plan spending
/// colorless mana alone (no color bit) is told from one that left the kinds to the payment.
pub(super) const CHOSEN: u8 = 1 << 7;

/// The bits of `Plan::colors` that name colors, one per color in W, U, B, R, G order.
pub(super) const COLORS: u8 = (1 << 5) - 1;

/// The most ways to spend a plan's mana that one search tries. A plan whose sources make
/// several colors each can be spent in exponentially many ways; past this, the colors left
/// untried are not offered.
const TRIES: u32 = 4096;

/// Calls `f` with each way to spend `units`, each `(kinds, n)`: `n` mana all of one kind among
/// the bits of `kinds` (W, U, B, R, G and C, as `ManaColor` indices), that pays `cost`, as the
/// kind each unit is spent as. `f` returns false to stop.
fn each(
    cost: ManaCost<impl UnsignedNumber>,
    units: &[(u8, u32)],
    f: &mut dyn FnMut(&[usize]) -> bool,
) {
    let mut amounts = [0_u32; KINDS];
    let mut picks = vec![0; units.len()];
    let mut tries = TRIES;
    walk(cost, units, 0, &mut amounts, &mut picks, &mut tries, f);
}

/// [`each`] from unit `i`, with `amounts` spent by the units before it as `picks` says.
fn walk(
    cost: ManaCost<impl UnsignedNumber>,
    units: &[(u8, u32)],
    i: usize,
    amounts: &mut [u32; KINDS],
    picks: &mut [usize],
    tries: &mut u32,
    f: &mut dyn FnMut(&[usize]) -> bool,
) -> bool {
    let Some(&(kinds, n)) = units.get(i) else {
        *tries -= 1;
        return !super::amounts_pay(*amounts, cost) || f(picks);
    };
    for kind in (0..KINDS).filter(|k| kinds & (1 << k) != 0) {
        if *tries == 0 {
            return false;
        }
        amounts[kind] += n;
        picks[i] = kind;
        let more = walk(cost, units, i + 1, amounts, picks, tries, f);
        amounts[kind] -= n;
        if !more {
            return false;
        }
    }
    true
}

/// The colors among `picks`, a bit per color: colorless is none.
fn colors_of(picks: &[usize]) -> u8 {
    picks
        .iter()
        .filter(|&&kind| kind < 5)
        .fold(0, |colors, &kind| colors | 1 << kind)
}

/// Each set of colors `units` can pay `cost` with, as a bit per set: bit `c` for the colors
/// `c`, a bit per color.
pub(super) fn choices(cost: ManaCost<impl UnsignedNumber>, units: &[(u8, u32)]) -> u32 {
    let mut found = 0_u32;
    each(cost, units, &mut |picks| {
        found |= 1 << colors_of(picks);
        true
    });
    found
}

/// The kind each of `units` is spent as to pay `cost` with exactly the colors `colors`, if
/// they can be.
pub(super) fn assign(
    cost: ManaCost<impl UnsignedNumber>,
    units: &[(u8, u32)],
    colors: u8,
) -> Option<Vec<usize>> {
    let mut found = None;
    each(cost, units, &mut |picks| {
        if colors_of(picks) == colors {
            found = Some(picks.to_vec());
        }
        found.is_none()
    });
    found
}
