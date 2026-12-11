//! What a plan leaves the rest of the turn: the costs ahead it keeps payable, alone and
//! together, which the human's payment compares between plans (§10).
//!
//! Implements: none. Estimates which costs a player may still pay.

use std::collections::BTreeMap;

use crate::bitboard::Bitboard;
use crate::card::{Hybrid, ManaCost};
use crate::layout::{Layout, Queue, Table};
use vellum_kernel::Number as _;

use super::{Ahead, Later, extra_taps_slot, plan_extra_used};
use crate::mana::solver::{Plan, PlanRef};
use crate::mana::sources::{Sources, capacity};
use crate::mana::{CLASSES, Taps, units::Supply};

/// What a plan leaves the rest of the turn, best first (§10). First, the most mana that later
/// costs payable together spend, then their colored and colorless symbols: an auto-tapper
/// keeps a Counterspell and a Brainstorm castable together rather than either alone, and
/// {U}{U} for Mana Drain rather than {1}{W} for Get Lost and {W} for Oust, of which the two
/// lands left would cast only one anyway. Then, of the costs payable each alone, the most
/// symbols of any one, how many, and their symbols in all: a cost hungry for colors is the
/// one a careless payment strands; a generic one is paid from whatever is left. Last, how
/// many creatures stay untapped, free to attack or block
/// (see [CR 508.1a](https://yawgatog.com/resources/magic-rules/#R5081a): "The chosen creatures
/// must be untapped"), so a dual taps before a mana creature when nothing else tells them
/// apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Outlook {
    together: u32,
    together_symbols: u32,
    most: u32,
    payable: u32,
    all: u32,
    creatures: u32,
}

/// How many payability checks [`Lookahead::together`] makes at most for one plan: a heuristic
/// bound on a search that grows with the subsets of the hand.
const TOGETHER_CHECKS: u32 = 128;

/// What [`Lookahead`] has found for one payment, shared by the outlooks of all its plans: with
/// lands that each make several kinds of mana, many plans leave the same supply.
#[derive(Default)]
pub(super) struct Memo {
    /// The costs searched so far, each keyed in `pays` by its place here.
    costs: Vec<ManaCost>,
    /// The answers of the rich path's payability searches ([`crate::mana::rich::PaysMemo`]).
    /// The first level of [`Lookahead::together`] also asks again what
    /// [`Lookahead::outlook`] asked of each cost alone.
    pays: crate::mana::rich::PaysMemo,
    /// The outlooks found, but for their creatures, by [`outlook_key`].
    outlooks: BTreeMap<Vec<u64>, Outlook>,
}

impl Memo {
    /// `cost`'s place in `costs`, added if new.
    fn id(&mut self, cost: ManaCost) -> usize {
        if let Some(i) = self.costs.iter().position(|&c| c == cost) {
            return i;
        }
        self.costs.push(cost);
        self.costs.len() - 1
    }
}

/// What paying a later cost's {T} does to a plan's leftover supply: the permanent it taps
/// is one the plan already taps, a permanent that makes no mana the supply counts, or one
/// whose mana, of these kinds and this much, the supply loses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Tapping {
    Tapped,
    #[default]
    Nothing,
    Takes(u8, u8),
}

/// The search for what a plan leaves, over its leftover mana and the costs ahead.
struct Lookahead<'a, L: Layout> {
    sources: &'a Sources<L>,
    plan: &'a Plan<L>,
    later: &'a [Later<L>],
    copies: &'a [u8],
    /// For each of `later`, what its {T} does to the plan's supply ([`Lookahead::tapping`]),
    /// the same for every supply a search of this plan reaches.
    tapping: L::Queue<Tapping, 32>,
    /// The places in `later` of the costs [`Lookahead::together`] may add to a set, in order:
    /// those of some mana whose permanent, if they tap one, the plan has not tapped.
    open: L::Queue<usize, 32>,
    extra_used: [u8; CLASSES],
    extra_max: u64,
    memo: &'a mut Memo,
}

impl<L: Layout> Lookahead<'_, L> {
    /// What the permanent `l` taps for its cost does to the plan's supply: a permanent the plan
    /// taps cannot tap again, and one tapping for an ability cannot also make mana for it.
    fn tapping(&self, l: &Later<L>) -> Tapping {
        let Some(slot) = l.taps else {
            return Tapping::Nothing;
        };
        if self.sources.taps_slot(&self.plan.taps, slot)
            || (!self.sources.extras.is_empty()
                && extra_taps_slot(self.sources, &self.extra_used, slot))
        {
            return Tapping::Tapped;
        }
        let classes = self.sources.classes();
        let Some(class) = classes.iter().find(|class| class.members.contains(slot)) else {
            return Tapping::Nothing;
        };
        // The supply counts twin abilities as one contribution from their shared source.
        let twin = class.twin().map(|index| {
            let other = &classes[usize::from(index)];
            (other.kinds, other.amount)
        });
        let (kinds, amount) = capacity(class.kinds, class.amount, twin);
        Tapping::Takes(kinds, amount)
    }

    /// `units` less the mana of the permanent the cost at `i` of `later` taps for it, or none
    /// if the plan taps it ([`Lookahead::tapping`]).
    fn without(&self, units: &Supply<L>, i: usize) -> Option<Supply<L>> {
        match self.tapping.as_slice()[i] {
            Tapping::Tapped => None,
            Tapping::Nothing => Some(*units),
            Tapping::Takes(kinds, amount) => {
                let mut u = *units;
                u.take(kinds, amount.into());
                Some(u)
            }
        }
    }

    fn pays_cost(
        &mut self,
        units: Supply<L>,
        tapping: Bitboard<L::Slot>,
        bonus_land: Option<(u8, u8)>,
        cost: ManaCost,
    ) -> bool {
        if units.pays(cost) {
            return true;
        }
        if self.sources.extras.is_empty() {
            return false;
        }
        let id = self.memo.id(cost);
        if tapping.is_empty() {
            return crate::mana::rich::pays_from_state_memo(
                &mut self.memo.pays,
                id,
                self.plan.left,
                self.sources,
                &self.plan.taps,
                self.plan.remembered,
                &self.extra_used,
                bonus_land,
                cost,
            )
            .unwrap_or(true);
        }
        let (without, without_extra) = tapping.fold(
            (self.plan.taps.clone(), self.extra_used),
            |(mut without, mut without_extra), slot| {
                self.sources.tap_one(&mut without, slot);
                for (i, e) in self.sources.extras.iter().enumerate() {
                    if e.members.contains(slot) {
                        without_extra[i] += 1;
                    }
                }
                (without, without_extra)
            },
        );
        crate::mana::rich::pays_from_state_memo(
            &mut self.memo.pays,
            id,
            self.plan.left,
            self.sources,
            &without,
            self.plan.remembered,
            &without_extra,
            bonus_land,
            cost,
        )
        .unwrap_or(true)
    }

    /// The outlook with `units` to pay with, and optional unplayed `bonus_land`.
    fn outlook(&mut self, units: Supply<L>, bonus_land: Option<(u8, u8)>) -> Outlook {
        let mut out = Outlook::default();
        for (i, l) in self.later.iter().enumerate() {
            let tapping = l.taps.map_or(Bitboard::EMPTY, Bitboard::single);
            if self
                .without(&units, i)
                .is_some_and(|u| self.pays_cost(u, tapping, bonus_land, l.cost))
            {
                let symbols = l.cost.symbol_count();
                out.most = out.most.max(symbols);
                out.payable += 1;
                out.all += symbols;
            }
        }
        let mut used: L::Queue<u8, 32> = Default::default();
        for _ in self.later {
            used.push_bounded(0); // One for each of `later`, in a list as long.
        }
        let mut best = (0, 0);
        let mut checks = TOGETHER_CHECKS;
        self.together(
            0,
            ManaCost::NONE,
            units,
            bonus_land,
            Bitboard::EMPTY,
            used.as_mut_slice(),
            &mut best,
            &mut checks,
        );
        (out.together, out.together_symbols) = best;
        out
    }

    /// Extends `sum`, costs payable together from `units`, by those from `start` on, keeping
    /// in `best` the most mana and then symbols of any such set. `tapping` holds the
    /// permanents the set's abilities tap, `used` how many of each cost's copies it pays.
    #[allow(clippy::too_many_arguments)]
    fn together(
        &mut self,
        start: usize,
        sum: ManaCost,
        units: Supply<L>,
        bonus_land: Option<(u8, u8)>,
        tapping: Bitboard<L::Slot>,
        used: &mut [u8],
        best: &mut (u32, u32),
        checks: &mut u32,
    ) {
        *best = (*best).max((
            u32::try_from(sum.total(0)).unwrap_or(u32::MAX),
            sum.symbol_count(),
        ));
        // No set below is payable past this, as each one's own supply is at most `units`.
        let most = units.total().saturating_add(self.extra_max);
        let later = self.later;
        let open = self.open.clone();
        let open = open.as_slice();
        for &i in &open[open.partition_point(|&i| i < start)..] {
            let l = &later[i];
            // A permanent taps once.
            if used[i] >= self.copies[i] || l.taps.is_some_and(|slot| tapping.contains(slot)) {
                continue;
            }
            // Heuristic combined future cost bounded by `ManaCost`'s `u8` fields.
            let mut next = sum;
            next.generic = next.generic.saturating_add(l.cost.generic);
            for (n, &k) in next.symbols.iter_mut().zip(&l.cost.symbols) {
                *n = n.saturating_add(k);
            }
            if !l.cost.hybrid.is_empty() {
                next.hybrid = plus_hybrid(next.hybrid, l.cost.hybrid);
            }
            // The supply is copied only for a set that might be paid.
            if next.total(0) > most {
                continue;
            }
            let Some(u) = self.without(&units, i) else {
                continue;
            };
            if next.total(0) > u.total() + self.extra_max {
                continue;
            }
            if *checks == 0 {
                return;
            }
            *checks -= 1;
            let mut tapping = tapping;
            if let Some(slot) = l.taps {
                tapping.insert(slot);
            }
            if !self.pays_cost(u, tapping, bonus_land, next) {
                continue;
            }
            used[i] += 1;
            self.together(i, next, u, bonus_land, tapping, used, best, checks);
            used[i] -= 1;
        }
    }
}

/// Both sets of hybrid symbols, out of line: a game with no hybrid cost never adds any.
#[cold]
#[inline(never)]
fn plus_hybrid(a: Hybrid, b: Hybrid) -> Hybrid {
    a.plus(b)
}

/// What `plan` leaves the rest of the turn ([`Outlook`]): with its leftover mana, and with
/// that of the best land the player may still play.
pub(super) fn outlook<L: Layout>(
    sources: &Sources<L>,
    plan: PlanRef<'_, L>,
    ahead: &Ahead<L>,
    creatures: &Taps<L>,
    extra_creatures: &[u8; CLASSES],
    memo: &mut Memo,
) -> Outlook {
    let extra_used = if sources.extras.is_empty() {
        [0; CLASSES]
    } else {
        plan_extra_used(plan.sequence)
    };
    let extra_max: u64 = sources
        .extras
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let avail = u64::from(e.count.saturating_sub(extra_used[i]));
            let per = e
                .activations
                .iter()
                .map(crate::mana::rich::RichActivation::total_mana)
                .max()
                .unwrap_or(0);
            avail * per
        })
        .sum();
    let mut look = Lookahead {
        sources,
        plan: plan.plan,
        later: ahead.later.as_slice(),
        copies: ahead.copies.as_slice(),
        tapping: L::Queue::default(),
        open: L::Queue::default(),
        extra_used,
        extra_max,
        memo,
    };
    for (i, l) in ahead.later.iter().enumerate() {
        let tapping = look.tapping(l);
        look.tapping.push_bounded(tapping); // One for each of `later`, in a list as long.
        // A cost of no mana spends none, and a permanent the plan taps cannot tap again.
        if l.cost.total(0) != 0 && !matches!(tapping, Tapping::Tapped) {
            look.open.push_bounded(i); // At most one for each of `later`, in a list as long.
        }
    }
    let units = sources.units(plan.left, &plan.taps);
    let key = outlook_key(&look, &units);
    let mut best = if let Some(&found) = look.memo.outlooks.get(&key) {
        found
    } else {
        let mut best = look.outlook(units, None);
        for &(kinds, amount) in ahead.lands.iter() {
            let mut u = units;
            u.add(kinds, amount.into());
            best = best.max(look.outlook(u, Some((kinds, amount))));
        }
        look.memo.outlooks.insert(key, best);
        best
    };
    // [`pay`] taps a class's other members before its creatures.
    let plain_creatures: u32 = sources
        .classes()
        .iter()
        .zip(plan.taps.iter().zip(creatures.iter()))
        .map(|(c, (&taps, &n))| u32::from(n.min(c.count() - taps)))
        .sum();
    let rich_creatures: u32 = sources
        .extras
        .iter()
        .enumerate()
        .map(|(i, e)| u32::from(extra_creatures[i].min(e.count.saturating_sub(extra_used[i]))))
        .sum();
    best.creatures = plain_creatures + rich_creatures;
    best
}

/// What [`Lookahead::outlook`] reads that differs between the plans of one payment, as one
/// list: the supply the plan leaves, what each later cost's {T} does to it, and where a rich
/// search may run, the plan's leftover pool, its taps, the remembered mana it spends and the
/// activations of each extra it uses. Two plans with the same key have the same outlook but
/// for their creatures.
fn outlook_key<L: Layout>(look: &Lookahead<'_, L>, units: &Supply<L>) -> Vec<u64> {
    let mut key: Vec<u64> = Vec::new();
    for (kinds, n) in units.nonempty() {
        key.push(u64::from(kinds));
        key.push(n.to_i64().unsigned_abs());
    }
    key.push(u64::MAX);
    key.extend(look.tapping.iter().map(|&t| match t {
        Tapping::Tapped => 0,
        Tapping::Nothing => 1,
        Tapping::Takes(kinds, amount) => 2 << 16 | u64::from(kinds) << 8 | u64::from(amount),
    }));
    if !look.sources.extras.is_empty() {
        key.push(u64::MAX);
        key.extend(look.plan.left.iter().map(|&n| n.into()));
        key.extend(look.plan.taps.iter().map(|&n| u64::from(n)));
        key.push(u64::from(look.plan.remembered));
        key.extend(look.extra_used.iter().map(|&n| u64::from(n)));
    }
    key
}
