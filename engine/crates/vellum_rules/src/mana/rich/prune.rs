//! The priced activations and searches a rich payment can do without: those whose every plan
//! is wasteful, or would never be offered beside the plans the plain path found.
//!
//! Implements: none. Prunes the search of `mana::rich::plans`.

use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::card::ManaCost;
use crate::layout::Layout;

use super::super::KINDS;
use super::super::solver::RankedPlans;
use super::super::sources::Sources;
use super::plans::{Priced, plan_taps};
use super::walk::{Free, is_free};

/// Whether no rich plan could be offered beside the plans in `out` of a payment `total` mana
/// strong from `init_pool` and `sources`, so [`super::plans::plans`] need not search. Where
/// every source and pool unit is one mana of a kind, no plan sacrifices, spends remembered
/// mana, gets a rider or costs life, and each activation of an extra makes at most one mana, a
/// rich plan either leaves mana in the pool or leaves none:
///
/// - One that leaves mana has a unit that pays no symbol of the cost or of a price. Without the
///   source that made it, or the activation that made it, whose price then needs paying no
///   more, the rest still pay, so the plan is wasteful (`plans::is_wasteful`).
/// - One that leaves none has the outcome of a plain plan that leaves none
///   ([`Sources::outcome`]) and taps at least `total` sources: each activation is one tap and
///   makes at most one mana, as each plain source does.
///
/// So once the plan of that outcome in `out`, which [`super::plans::plans`] compares a
/// candidate of it with, taps no more than `total` sources, every rich plan is wasteful or the
/// same outcome tapping no fewer, and none is offered. With Talon Gates of Madara on the
/// battlefield, nearly every payment the plain path finds is such a plan.
pub(super) fn offers_nothing<L: Layout>(
    sources: &Sources<L>,
    init_pool: [L::Mana; KINDS],
    total: u64,
    out: &RankedPlans<L>,
) -> bool {
    let units = !sources.has_memory()
        && !sources.has_consumed
        && sources.remembered().is_empty()
        && init_pool.iter().all(|n| n.is_zero())
        && sources
            .classes()
            .iter()
            .all(|c| c.amount == 1 && !c.is_restricted() && c.twin().is_none() && !c.is_costly());
    let priced = (0..sources.extras.len()).all(|ei| {
        !is_free(sources, ei)
            && sources.extras[ei]
                .activations
                .iter()
                .all(|act| !act.restricted && !act.consumed && !act.rider && act.total_mana() <= 1)
    });
    let plain = ([L::Mana::ZERO; KINDS], 0, 0, false, 0, (false, 0));
    units
        && priced
        && out
            .plans()
            .iter()
            .find(|&q| sources.outcome(q) == plain)
            .is_some_and(|q| u64::try_from(plan_taps(q)).is_ok_and(|taps| taps <= total))
}

/// The kinds of mana every unit that could pay a price can be, where a plan makes at most one
/// priced activation and a price is paid only by tapping plain sources that each make one mana:
/// no floating or remembered mana, no free extra, and one activation of a priced extra at most.
/// `None` where those do not hold.
///
/// A search that taps no class of a source's larger amount (`tap_alternatives` false) reads
/// such a source as its class of the smaller amount alone, a plain one.
pub(super) fn recolored_kinds<L: Layout>(
    sources: &Sources<L>,
    free: &[Free<L::Mana>],
    init_pool: [L::Mana; KINDS],
    tap_alternatives: bool,
) -> Option<u8> {
    let priced: u16 = (0..sources.extras.len())
        .filter(|&ei| !is_free(sources, ei))
        .map(|ei| u16::from(sources.extras[ei].count))
        .sum();
    if priced != 1
        || sources.remembers()
        || !sources.remembered().is_empty()
        || !free.is_empty()
        || init_pool.iter().any(|n| !n.is_zero())
    {
        return None;
    }
    let mut kinds = u8::MAX;
    let classes = sources.classes();
    for class in classes {
        if !tap_alternatives && class.is_alternative() {
            continue;
        }
        let plain_twin = !tap_alternatives
            && class
                .twin()
                .is_some_and(|tw| classes[usize::from(tw)].is_alternative());
        if class.amount != 1 || class.is_restricted() || (class.twin().is_some() && !plain_twin) {
            return None;
        }
        kinds &= class.kinds;
    }
    Some(kinds)
}

/// What makes a priced activation's mana one a plan can do without ([`only_wasteful`]).
pub(super) struct Spare {
    /// [`recolored_kinds`].
    pub(super) recolored: Option<u8>,
    /// The kinds of mana some symbol of the cost or of a price needs, where every price is
    /// generic: mana of other kinds pays only generic mana or is left in the pool.
    pub(super) needed: Option<u8>,
}

/// Whether `price` has only generic mana.
pub(super) fn generic_only(price: ManaCost) -> bool {
    price.x == 0 && price.hybrid.is_empty() && price.symbols.iter().all(|&n| n == 0)
}

/// Whether every plan making `option` is wasteful (`plans::is_wasteful`), so the search may
/// leave it out. It turns a generic price into no more mana than the price, and its source
/// makes no more than the price at once, so a plan making it taps sources that make at least
/// what it pays with one fewer activation, as `plans::is_wasteful` asks. Without it, the mana
/// that paid the price pays all its mana paid, where either:
///
/// - every unit that could pay the price can be each kind it makes ([`Spare::recolored`]), so
///   the sources that paid the price make that mana instead. With Yavimaya, Cradle of Growth
///   making every land a Forest, Talon Gates of Madara's "{1}, {T}: Add one mana of any color"
///   for {G} is such an option;
/// - or no symbol needs a kind it makes ([`Spare::needed`]), so that mana pays only generic
///   mana or is left in the pool, as the mana that paid the price can be. Talon Gates of
///   Madara's ability for {B} is such an option when paying for a white and blue spell.
pub(super) fn only_wasteful<L: Layout>(
    option: &Priced<L::Mana>,
    sources: &Sources<L>,
    spare: &Spare,
) -> bool {
    let price = option.price;
    let made: u64 = option.made.iter().map(|m| m.to_u64()).sum();
    let kinds = (0..KINDS)
        .filter(|&k| !option.made[k].is_zero())
        .fold(0u8, |m, k| m | (1 << k));
    let spare_kinds = spare.recolored.is_some_and(|all| kinds & !all == 0)
        || spare.needed.is_some_and(|needed| kinds & needed == 0);
    spare_kinds
        && !sources.remembers()
        && generic_only(price)
        && price.generic > 0
        && option.restricted_made.iter().all(|m| m.is_zero())
        && made <= u64::from(price.generic)
        && sources.extras[usize::from(option.extra)].most <= u64::from(price.generic)
}
