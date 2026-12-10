//! Mana counted by what it can pay for: the units a payment draws on, and whether they pay a
//! cost (architecture §10).
//!
//! Implements: CR 107.4a, CR 107.4e

use vellum_card::mana::{HybridCounts as _, SymbolCount};
use vellum_kernel::mana_memory::REMEMBERED_MANA;
use vellum_kernel::{Number, Slot};

use super::KINDS;
use super::remembered::RESTRICTED;
use super::solver::Plan;
use super::sources::Sources;
use crate::card::ManaCost;
use crate::layout::{Layout, Small, Table, UnsignedNumber};

/// Mana available to pay with, counted by the set of kinds each unit can be: a floating
/// {W} is one unit of `{W}`, an untapped Tundra one unit of `{W, U}`, a Mana Crypt two units
/// of `{C}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Units<N: Number = u16> {
    by_kinds: [N; 1 << KINDS],
    /// A bit per set of kinds with a unit, so reading the units skips the empty sets.
    some: u64,
}

pub(super) type Supply<L> = Units<<L as Layout>::ManaSupply>;

// Plain supplies and plans count at most one byte of mana per slot. Twin sources share
// that contribution, and a convoke or improvise payment substitutes one unit for a slot's
// mana. The land lookahead uses the slot of the unplayed land. The cached restricted scan
// can add another unit per restricted source, so reserve room for that and remembered mana
// beside the floating mana of one kind.
const _: () = assert!(
    Slot::COUNT * u8::MAX as usize
        + <Small as Layout>::Mana::MAX as usize
        + RESTRICTED
        + REMEMBERED_MANA
        <= <Small as Layout>::ManaSupply::MAX as usize
);

/// A rich check can count a permanent's own mana and the mana an outlet makes by tapping
/// or sacrificing it. Keep that supply wide even in Small, saturating at `i64::MAX`
/// (~9.2 quintillion) in Large so `Units<i64>` stays 64-bit.
pub(super) type RichSupply = Units<i64>;

impl<N: Number> Default for Units<N> {
    fn default() -> Self {
        Units::NONE
    }
}

impl<N: Number> Units<N> {
    pub(super) const NONE: Self = Self {
        by_kinds: [N::ZERO; 1 << KINDS],
        some: 0,
    };

    /// A supply containing only the player's floating mana, which has one kind per bucket.
    #[inline]
    pub(super) fn from_pool<L: Layout<ManaSupply = N>>(pool: &[L::Mana; KINDS]) -> Self {
        let mut units = Self::NONE;
        for (index, &amount) in pool.iter().enumerate() {
            let kinds = 1 << index;
            units.by_kinds[kinds] = L::mana_supply(amount);
            units.some |= u64::from(!amount.is_zero()) << kinds;
        }
        units
    }

    /// Adds `n` units, saturating at `N::MAX` when a `Large` mana pool approaches `i64::MAX`.
    pub fn add(&mut self, kinds: u8, n: N) {
        let k = &mut self.by_kinds[usize::from(kinds)];
        debug_assert!(n >= N::ZERO, "mana supply additions are non-negative");
        *k = k.saturating_add(n);
        if !k.is_zero() {
            self.some |= 1 << kinds;
        }
    }

    /// Takes back `n` units that [`Units::add`] added. The caller counted the units being taken.
    pub(super) fn take(&mut self, kinds: u8, n: N) {
        let k = &mut self.by_kinds[usize::from(kinds)];
        debug_assert!(*k >= n, "units taken that were added");
        *k -= n;
        if k.is_zero() {
            self.some &= !(1 << kinds);
        }
    }

    /// The sets of kinds with units, and how many each has, in order of the sets.
    pub(super) fn nonempty(&self) -> impl Iterator<Item = (u8, N)> + '_ {
        let mut some = self.some;
        std::iter::from_fn(move || {
            if some == 0 {
                return None;
            }
            let kinds = u8::try_from(some.trailing_zeros()).expect("a bit in a u64");
            some &= some - 1;
            Some((kinds, self.by_kinds[usize::from(kinds)]))
        })
    }

    pub(super) fn total(&self) -> u64 {
        self.nonempty().fold(0u64, |acc, (_, n)| {
            acc.saturating_add(n.to_i64().unsigned_abs())
        })
    }

    /// Whether these units can pay `cost` (X already announced): [`pays`].
    pub fn pays(&self, cost: ManaCost<impl UnsignedNumber, impl SymbolCount>) -> bool {
        pays(cost, self.total(), |mask, need| {
            covers(self.nonempty(), mask, need)
        })
    }

    /// The units grouped by their set of kinds, the form [`Units::pays`] checks.
    pub(super) fn groups(&self) -> Groups<N> {
        let mut g = Groups {
            total: 0,
            kinds: [0; 1 << KINDS],
            units: [N::ZERO; 1 << KINDS],
            len: 0,
        };
        for (kinds, n) in self.nonempty() {
            g.kinds[g.len] = kinds;
            g.units[g.len] = n;
            g.total = g.total.saturating_add(n.to_i64().unsigned_abs());
            g.len += 1;
        }
        g
    }
}

/// Untapped sources that each tap for one of two mana abilities whose mana no single count of
/// units says, because the two differ both in the kinds of mana they make and in how much: a
/// land that taps for {G} or {C}, or for {C}{C} spent only on some spells. `a` and `b` are the
/// kinds of each ability's mana, a bit per kind, and how much one activation makes; `count` is
/// how many such sources are untapped. [`super::sources::capacity`] counts each as the
/// smaller amount of either kind, which says no to a cost that one ability's mana pays.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Either {
    pub(super) a: (u8, u8),
    pub(super) b: (u8, u8),
    pub(super) count: u8,
}

/// The most ways [`Units::pays_with_either`] splits the sources between their two abilities.
/// Past it, each source counts as [`super::sources::capacity`] says, which may say no to a cost
/// a payment could make but never yes to one it cannot. A game reaches it only with many such
/// sources of different cards untapped at once.
const MOST_SPLITS: u32 = 1024;

impl<N: Number + From<u16>> Units<N> {
    /// Whether these units and the mana of the sources in `either` pay `cost` (X already
    /// announced): every split of each group of sources between its two abilities is tried,
    /// since the controller of each source chooses which of its mana abilities to activate
    /// (see [CR 605.3a]): "A player may activate an activated mana ability ... whenever they
    /// are casting a spell or activating an ability that requires a mana payment".
    ///
    /// [CR 605.3a]: https://yawgatog.com/resources/magic-rules/#R6053a
    #[cold]
    #[inline(never)]
    pub(super) fn pays_with_either(
        self,
        either: &[Either],
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    ) -> bool {
        let splits = either
            .iter()
            .try_fold(1u32, |n, e| n.checked_mul(u32::from(e.count) + 1));
        if splits.is_none_or(|n| n > MOST_SPLITS) {
            let mut u = self;
            for e in either {
                let (kinds, amount) = super::sources::capacity(e.a.0, e.a.1, Some(e.b));
                u.add(kinds, (u16::from(amount) * u16::from(e.count)).into());
            }
            return u.pays(cost);
        }
        self.split(either, cost)
    }

    /// [`Units::pays_with_either`] within [`MOST_SPLITS`].
    fn split(
        self,
        either: &[Either],
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    ) -> bool {
        let Some((e, rest)) = either.split_first() else {
            return self.pays(cost);
        };
        (0..=e.count).any(|on_a| {
            let mut u = self;
            u.add(e.a.0, (u16::from(e.a.1) * u16::from(on_a)).into());
            u.add(e.b.0, (u16::from(e.b.1) * u16::from(e.count - on_a)).into());
            u.split(rest, cost)
        })
    }
}

/// Units grouped by their set of kinds, with their total: what [`Units::pays`] reads, kept by
/// [`super::Funds`] for the many checks of one decision.
#[derive(Clone, Copy, Debug)]
pub(super) struct Groups<N: Number> {
    total: u64,
    /// The first `len` sets of kinds with units, and how many units each has.
    kinds: [u8; 1 << KINDS],
    units: [N; 1 << KINDS],
    len: usize,
}

impl<N: Number> Groups<N> {
    /// [`Units::pays`].
    pub(super) fn pays(&self, cost: ManaCost<impl UnsignedNumber, impl SymbolCount>) -> bool {
        pays(cost, self.total, |mask, need| {
            let groups = self.kinds[..self.len]
                .iter()
                .copied()
                .zip(self.units.iter().copied());
            covers(groups, mask, need)
        })
    }
}

/// Enough eligible units to cover these symbols. Stop as soon as their need is met.
#[inline]
fn covers<N: Number>(groups: impl Iterator<Item = (u8, N)>, mask: u8, need: u64) -> bool {
    let mut missing = i64::try_from(need).expect("symbol counts fit in i64");
    for (kinds, n) in groups {
        if kinds & mask != 0 {
            missing -= n.to_i64();
            if missing <= 0 {
                return true;
            }
        }
    }
    missing == 0
}

/// Whether units, `total` of them, of which `cover` checks whether enough can be one of a set of kinds,
/// pay `cost` (X already announced).
///
/// Colored and colorless symbols need units of their kind
/// ([CR 107.4a](https://yawgatog.com/resources/magic-rules/#R1074a)): "Colored mana in
/// costs can be paid only with the appropriate color of mana."; generic symbols take
/// any. That is a bipartite matching, and by Hall's theorem it exists exactly when every
/// set of symbol kinds has at least as many units able to pay one of them as it has
/// symbols, and the units cover the total. Only sets of kinds the cost has symbols of can
/// fail the condition: adding a kind with no symbols adds no need. A source that makes
/// several mana of one kind it chooses counts as several independent units, which colorless
/// rocks are.
#[inline]
fn pays(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    total: u64,
    cover: impl Fn(u8, u64) -> bool,
) -> bool {
    debug_assert_eq!(cost.x, 0, "X is announced before payment");
    if !cost.hybrid.is_empty() {
        return pays_hybrid(cost, total, cover);
    }
    if total < cost.total(0) {
        return false;
    }
    let present = symbol_kinds(cost);
    let mut mask = present;
    while mask != 0 {
        if !cover(mask, symbols_in(cost, mask)) {
            return false;
        }
        mask = (mask - 1) & present;
    }
    true
}

/// The kinds `cost` has colored or colorless symbols of, a bit per kind.
#[inline]
pub(super) fn symbol_kinds(cost: ManaCost<impl UnsignedNumber, impl SymbolCount>) -> u8 {
    (0..KINDS)
        .filter(|&k| Into::<u64>::into(cost.symbols[k]) != 0)
        .fold(0u8, |m, k| m | (1 << k))
}

/// How many colored and colorless symbols of `cost` are of the kinds in `mask`.
#[inline]
fn symbols_in(cost: ManaCost<impl UnsignedNumber, impl SymbolCount>, mask: u8) -> u64 {
    (0..KINDS)
        .filter(|&k| mask & (1 << k) != 0)
        .map(|k| cost.symbols[k].into())
        .sum()
}

/// [`pays`] for a cost with hybrid symbols. A hybrid symbol is paid by a unit of either of its
/// colors ([CR 107.4e]): "A hybrid symbol such as {W/U} can be paid with either white or blue
/// mana". The matching of symbols to units exists exactly when, for every set of kinds, the
/// units that can be one of them are at least as many as the symbols whose kinds all lie in
/// it: the symbols a set of units is the only payer of. Kept apart so that a cost with no
/// hybrid symbol reads none of it.
///
/// [CR 107.4e]: https://yawgatog.com/resources/magic-rules/#R1074e
#[cold]
#[inline(never)]
fn pays_hybrid(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    total: u64,
    cover: impl Fn(u8, u64) -> bool,
) -> bool {
    if total < cost.total(0) {
        return false;
    }
    let present = symbol_kinds(cost) | cost.hybrid.colors();
    let mut mask = present;
    while mask != 0 {
        let need = symbols_in(cost, mask)
            + (cost.hybrid.pairs())
                .filter(|&(pair, _)| pair & !mask == 0)
                .map(|(_, n)| n)
                .sum::<u64>();
        if !cover(mask, need) {
            return false;
        }
        mask = (mask - 1) & present;
    }
    true
}

/// Whether `plan` (whose total units equal `cost.total(0)` with no multi-mana source tapped)
/// covers all colored/colorless/hybrid symbols of `cost`. Fast-paths 0-, 1- and 2-color
/// non-hybrid costs without building a 136-byte [`Units`] table.
/// Saturating sum of a player's six mana buckets.
pub(super) fn sum_mana<M: UnsignedNumber>(a: [M; KINDS]) -> u64 {
    a.into_iter().fold(0, |s, n| s.saturating_add(n.to_u64()))
}

/// The units `plan` spends that leave no choice: its floating mana, the mana that remembers it
/// spends and each tapped source of one mana. With `MEMORY`, as in `solver::walk`.
pub(super) fn fixed_units<L: Layout, const MEMORY: bool>(
    sources: &Sources<L>,
    plan: &Plan<L>,
) -> Supply<L> {
    let mut units = Supply::<L>::NONE;
    for (k, &n) in plan.spend.iter().enumerate() {
        units.add(1 << k, L::mana_supply(n));
    }
    if MEMORY {
        for (i, &(_, kind, _)) in sources.remembered().iter().enumerate() {
            if plan.remembered & (1 << i) != 0 {
                units.add(1 << kind, 1_u8.into());
            }
        }
    }
    for (c, &taps) in sources.classes().iter().zip(plan.taps.iter()) {
        if c.amount == 1 {
            units.add(c.kinds, taps.into());
        }
    }
    units
}

#[inline]
pub(super) fn exact_pays<L: Layout, const MEMORY: bool>(
    cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    sources: &Sources<L>,
    plan: &Plan<L>,
) -> bool {
    let classes = sources.classes();
    if cost.hybrid.is_empty() {
        let present = symbol_kinds(cost);
        match present.count_ones() {
            0 => return true,
            1 => {
                let k = present.trailing_zeros() as usize;
                let mut have = plan.spend[k].to_u64();
                if MEMORY {
                    for (i, &(_, kind, _)) in sources.remembered().iter().enumerate() {
                        if plan.remembered & (1 << i) != 0 && usize::from(kind) == k {
                            have = have.saturating_add(1);
                        }
                    }
                }
                for (c, &n) in classes.iter().zip(plan.taps.iter()) {
                    if n > 0 && c.kinds & present != 0 {
                        have = have.saturating_add(u64::from(n));
                    }
                }
                return have >= cost.symbols[k].into();
            }
            2 => {
                let k1 = present.trailing_zeros() as usize;
                let b1 = 1u8 << k1;
                let b2 = present & !b1;
                let k2 = b2.trailing_zeros() as usize;
                let (need1, need2) = (
                    Into::<u64>::into(cost.symbols[k1]),
                    Into::<u64>::into(cost.symbols[k2]),
                );
                let mut have1 = plan.spend[k1].to_u64();
                let mut have2 = plan.spend[k2].to_u64();
                let mut have_both = have1.saturating_add(have2);
                if MEMORY {
                    for (i, &(_, kind, _)) in sources.remembered().iter().enumerate() {
                        if plan.remembered & (1 << i) != 0 {
                            let bit = 1u8 << kind;
                            if bit == b1 {
                                have1 = have1.saturating_add(1);
                                have_both = have_both.saturating_add(1);
                            } else if bit == b2 {
                                have2 = have2.saturating_add(1);
                                have_both = have_both.saturating_add(1);
                            }
                        }
                    }
                }
                for (c, &n) in classes.iter().zip(plan.taps.iter()) {
                    if n > 0 && c.kinds & present != 0 {
                        let n = u64::from(n);
                        have_both = have_both.saturating_add(n);
                        if c.kinds & b1 != 0 {
                            have1 = have1.saturating_add(n);
                        }
                        if c.kinds & b2 != 0 {
                            have2 = have2.saturating_add(n);
                        }
                    }
                }
                return have1 >= need1 && have2 >= need2 && have_both >= need1 + need2;
            }
            _ => {}
        }
    }
    let mut units = Units::<L::ManaSupply>::NONE;
    for (k, &n) in plan.spend.iter().enumerate() {
        if !n.is_zero() {
            units.add(1 << k, L::mana_supply(n));
        }
    }
    if MEMORY {
        for (i, &(_, kind, _)) in sources.remembered().iter().enumerate() {
            if plan.remembered & (1 << i) != 0 {
                units.add(1 << kind, 1_u8.into());
            }
        }
    }
    for (c, &n) in classes.iter().zip(plan.taps.iter()) {
        if n > 0 {
            units.add(c.kinds, n.into());
        }
    }
    units.pays(cost)
}

/// Pays one unit toward `remaining`: a colored or colorless symbol of its kind if one is
/// left, then a hybrid symbol with a half of its kind, generic mana otherwise. Paying a symbol
/// of the unit's own kind first is never worse, and a hybrid symbol before generic mana
/// neither: generic mana takes any unit. Between two hybrid pairs that share the kind, it pays
/// the first in [`crate::card::Hybrid::PAIRS`] order.
pub(crate) fn pay_unit<N: UnsignedNumber, S: SymbolCount>(
    remaining: &mut ManaCost<N, S>,
    kind: usize,
) {
    if remaining.symbols[kind] != S::NO_SYMBOLS {
        remaining.symbols[kind] -= S::from(1);
    } else if let Some(pair) = hybrid_pair(*remaining, kind) {
        remaining.hybrid = remaining.hybrid.without_one(pair);
    } else {
        debug_assert!(!remaining.generic.is_zero());
        remaining.generic -= N::ONE;
    }
}

/// Whether a unit of `kind` can pay part of `remaining`.
pub(crate) fn helps<S: SymbolCount>(
    remaining: ManaCost<impl UnsignedNumber, S>,
    kind: usize,
) -> bool {
    remaining.symbols[kind] != S::NO_SYMBOLS
        || !remaining.generic.is_zero()
        || hybrid_pair(remaining, kind).is_some()
}

/// The first hybrid pair of `remaining` with a half of `kind` (see CR 107.4e).
#[inline]
fn hybrid_pair(
    remaining: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    kind: usize,
) -> Option<u8> {
    if remaining.hybrid.is_empty() {
        None
    } else {
        first_pair_with(remaining.hybrid, kind)
    }
}

/// [`hybrid_pair`] of a cost with hybrid symbols, out of line.
#[cold]
#[inline(never)]
fn first_pair_with(hybrid: impl vellum_card::mana::HybridCounts, kind: usize) -> Option<u8> {
    hybrid
        .pairs()
        .map(|(pair, _)| pair)
        .find(|&pair| pair & (1 << kind) != 0)
}

#[cfg(test)]
mod tests {
    use super::Units;
    use crate::card::mana;

    const W: u8 = 1;
    const U: u8 = 1 << 1;
    const B: u8 = 1 << 2;
    const G: u8 = 1 << 4;

    fn units(of: &[(u8, u16)]) -> Units {
        let mut u = Units::NONE;
        for &(kinds, n) in of {
            u.add(kinds, n);
        }
        u
    }

    #[test]
    fn a_hybrid_symbol_is_paid_by_either_color() {
        let cost = mana("{1}{W/B}{W/B}");
        assert!(units(&[(W, 2), (G, 1)]).pays(cost));
        assert!(units(&[(B, 2), (G, 1)]).pays(cost));
        assert!(units(&[(W, 1), (B, 1), (G, 1)]).pays(cost));
        assert!(!units(&[(W, 1), (G, 2)]).pays(cost));
        assert!(!units(&[(W, 1), (B, 1)]).pays(cost));
        assert!(units(&[(W, 1), (B, 1)]).groups().pays(mana("{W/B}{W/B}")));
        assert!(!units(&[(W, 1), (U, 2)]).groups().pays(mana("{W/B}{W/B}")));
    }

    #[test]
    fn hybrid_and_colored_symbols_share_units() {
        // {W}{W/U}: two units of W pay it; a W and a U do; two U do not.
        let cost = mana("{W}{W/U}");
        assert!(units(&[(W, 2)]).pays(cost));
        assert!(units(&[(W, 1), (U, 1)]).pays(cost));
        assert!(!units(&[(U, 2)]).pays(cost));
        // Leyline of the Guildpact's four pairs, each sharing green.
        let leyline = mana("{G/W}{G/U}{B/G}{R/G}");
        assert!(units(&[(G, 4)]).pays(leyline));
        assert!(!units(&[(W, 2), (U, 2)]).pays(leyline));
        assert!(units(&[(W, 1), (U, 1), (B, 1), (G, 1)]).pays(leyline));
    }
}
