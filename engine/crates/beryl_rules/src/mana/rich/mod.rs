//! The mana solver's path for what its classes of sources cannot say: mana abilities with a
//! price ([`crate::table::is_priced`]) and products of several terms or of a counted amount
//! ([`crate::card::Ability::product`]). It is entered only in a game whose cards have one
//! ([`Capability::PricedMana`], [`Capability::ManaChanges`]), and only where the plain path
//! found no payment ([`super::Funds::pays_for`]) or after it listed its plans
//! ([`super::plans_accepting`]), so a game without these cards runs none of it.
//!
//! A payment here is a sequence: mana abilities activated in order, each paying its own price
//! from the mana in the pool as it then stands, the floating mana and what earlier activations
//! made, and then the cost paid from the pool (see [CR 605.3a]): "A player may activate an
//! activated mana ability whenever they have priority, whenever they are casting a spell or
//! activating an ability that requires a mana payment, or whenever a rule or effect asks for a
//! mana payment".
//!
//! Implements: none. Plans and carries out sequences of priced or multi-term mana abilities.
//!
//! [CR 605.3a]: https://yawgatog.com/resources/magic-rules/#R6053a

mod manual;
mod objects;
mod outlets;
mod payability;
mod plans;
mod terms;
mod walk;

use beryl_kernel::{Number, UnsignedNumber};

use std::collections::BTreeSet;

use crate::bitboard::Bitboard;
use crate::card::{AbilityIx, AbilityKind, INTRINSIC_MANA, ManaColor, ManaCost, ManaSet};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small, Table};
use crate::replacement::event::{self, Sink};
use crate::state::{AbilityRef, PendingTrigger, State, TriggeredAbility};
use crate::table::{Capability, GameTable, is_priced};

use super::pay::{activate_consuming, activate_restricted, human_taps, tapped_source};
use super::pool::{Funds, Outlets};
use super::remembered::{self, Paying};
use super::solver::Plan;
use super::sources::Sources;
use super::units::Units;
use super::{CLASSES, KINDS, Taps, amounts_pay};

pub(super) use super::units::RichSupply;
pub(super) use manual::{manual_can_spend_after, manual_extra_options, manual_pay_extra};
pub(super) use objects::pays_with_objects;
pub(super) use outlets::pays_through_outlets;
pub(crate) use outlets::{Outlet, outlets};
pub(super) use plans::{each_plan, plans};
pub(super) use terms::{EvaluatedTerm, RichActivation, collect_extra};

/// A class of interchangeable sources the plain classes cannot say: permanents with a priced mana
/// ability ([`is_priced`]) or a mana ability whose product one [`ManaSet`] cannot say.
#[derive(Clone, Debug)]
pub(crate) struct Extra<L: Layout = Small> {
    pub(super) members: Bitboard<L::Slot>,
    pub(super) count: u8,
    /// Maximum output of one activation, before paying its price.
    pub(super) most: u64,
    free: std::cell::OnceCell<Option<payability::FreeCapacity>>,
    outcomes: std::cell::OnceCell<Result<Vec<terms::Outcome<L::Mana>>, Full>>,
    pub(super) least: crate::query::DefinitionKey<L::Card>,
    pub(super) activations: Vec<RichActivation<L::Mana>>,
}

/// One activation in a rich plan's sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Step<M> {
    pub(super) extra: u8,
    pub(super) activation: u8,
    pub(super) price_spend: [u32; KINDS],
    /// Unrestricted mana added to the pool by this activation.
    pub(super) made: [M; KINDS],
    /// Restricted mana added to `remembered_mana` by this activation (zero unless restricted).
    pub(super) restricted_made: [M; KINDS],
}

/// The sequence of activations a rich [`Plan`] performs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Sequence<M> {
    /// `(class_index, color_index)` for each plain source tapped before the sequence.
    pub(super) plain: Vec<(u8, u8)>,
    pub(super) steps: Vec<Step<M>>,
    /// Concrete unrestricted mana spent from the pool on the final cost.
    pub(super) final_spend: [u32; KINDS],
    /// Concrete restricted mana from `steps` spent on the final cost.
    pub(super) restricted_spend: [u32; KINDS],
}

impl<M> Sequence<M> {
    #[cold]
    #[inline(never)]
    pub(super) fn sacrificed<L: Layout>(&self, extras: &[Extra<L>]) -> u16 {
        self.steps.iter().fold(0, |count, step| {
            let activation =
                &extras[usize::from(step.extra)].activations[usize::from(step.activation)];
            count + u16::from(activation.consumed)
        })
    }
}

/// Whether any extra source has a restricted mana ability with a rider.
pub(super) fn has_rider<L: Layout>(extras: &[Extra<L>]) -> bool {
    extras.iter().any(|e| e.activations.iter().any(|a| a.rider))
}

/// Whether `plan`'s rich sequence spends restricted mana from an activation with a rider.
pub(super) fn rides<L: Layout>(extras: &[Extra<L>], sequence: Option<&Sequence<L::Mana>>) -> bool {
    sequence.is_some_and(|seq| {
        seq.steps.iter().any(|st| {
            extras[usize::from(st.extra)].activations[usize::from(st.activation)].rider
                && st
                    .restricted_made
                    .iter()
                    .zip(seq.restricted_spend)
                    .any(|(&m, s)| !m.is_zero() && s > 0)
        })
    })
}

/// Whether the permanent in `slot` has any priced mana ability, multi-term/counted mana
/// ability, or live mana-changing effect that applies to it.
#[cold]
#[inline(never)]
pub(super) fn has_extra_mana<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    (s.has_mana_changes() && super::changes::matches_any(s, t, slot))
        || has_rich_ability(s, t, slot)
}

pub(super) fn has_rich_ability<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    s.abilities(t, slot).any(|(_, a)| {
        is_priced(a)
            || (a.kind() == AbilityKind::Mana
                && a.produces() == ManaSet::NONE
                && !crate::table::has_dynamic_kinds(a))
    })
}

/// Whether `player`, whose funds the plain path found are `funds`, can pay `cost` with none of
/// `exclude` for what `paying` is for by activating priced mana abilities or abilities whose
/// product the classes cannot say, where the plain path found they cannot
/// ([`Funds::pays_for`]).
#[cold]
#[inline(never)]
pub(super) fn pays<L: Layout>(
    funds: &Funds<L>,
    s: &State<L>,
    t: &GameTable,
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
    exclude: Bitboard<L::Slot>,
    paying: Paying<L>,
    outlets: Outlets,
) -> bool {
    let Ok(sources) = Sources::of(s, t, funds.player(), exclude, paying) else {
        // More classes than Small holds: say it may be paid so the payment's own scan widens.
        return true;
    };
    pays_with_sources(s, funds.player(), cost, &sources).unwrap_or(true)
        || (outlets == Outlets::Count
            && t.can(Capability::PricedMana)
            // Too many classes for Small, as above.
            && pays_through_outlets(s, t, funds.player(), cost, exclude, paying).unwrap_or(true))
}

/// [`pays`] with `sources` already built.
#[cold]
#[inline(never)]
pub(super) fn pays_with_sources<L: Layout>(
    s: &State<L>,
    player: Seat,
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
    sources: &Sources<L>,
) -> Result<bool, Full> {
    if sources.extras.is_empty() {
        return Ok(false);
    }
    let pool = s.player(player).mana().amounts();
    pays_from_state(pool, sources, &Table::filled(0), 0, &[0; CLASSES], cost)
}

/// Whether `cost` is payable starting from `pool`, the untapped plain sources not in `taps`, the
/// remembered mana not in `rem_used`, and the extras not in `extra_used`.
pub(super) fn pays_from_state<L: Layout>(
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    taps: &Taps<L>,
    rem_used: u8,
    extra_used: &[u8; CLASSES],
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
) -> Result<bool, Full> {
    pays_from_state_with(
        pool,
        sources,
        taps,
        rem_used,
        extra_used,
        None,
        cost,
        &RichSupply::NONE,
    )
}

/// [`pays_from_state`] with an optional unplayed land `(kinds, amount)` the look-ahead
/// considers, and the units of `spare` beside, which pay the cost and never a price, as the
/// creatures or artifacts tapped for convoke or improvise do.
#[allow(clippy::too_many_arguments)]
pub(super) fn pays_from_state_with<L: Layout>(
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    taps: &Taps<L>,
    rem_used: u8,
    extra_used: &[u8; CLASSES],
    bonus_land: Option<(u8, u8)>,
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
    spare: &RichSupply,
) -> Result<bool, Full> {
    let mut base = RichSupply::NONE;
    for (k, &n) in pool.iter().enumerate() {
        base.add(1 << k, n.into());
    }
    if let Some((kinds, amount)) = bonus_land {
        base.add(kinds, amount.into());
    }
    pays_from_units_with(base, sources, taps, rem_used, extra_used, cost, spare)
}

/// Whether `cost` is payable from the units of `base`, which may pay a price or the cost, those
/// of `spare`, which pay only the cost, and every source of `sources`.
pub(super) fn pays_from_units<L: Layout>(
    base: &RichSupply,
    sources: &Sources<L>,
    spare: &RichSupply,
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
) -> Result<bool, Full> {
    pays_from_units_with(
        *base,
        sources,
        &Table::filled(0),
        0,
        &[0; CLASSES],
        cost,
        spare,
    )
}

/// [`pays_from_state_with`] with the pool and any unplayed land already counted in `base`.
fn pays_from_units_with<L: Layout>(
    mut base: RichSupply,
    sources: &Sources<L>,
    taps: &Taps<L>,
    rem_used: u8,
    extra_used: &[u8; CLASSES],
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
    spare: &RichSupply,
) -> Result<bool, Full> {
    let mut restricted = *spare;
    for (i, &(_, kind, _)) in sources.remembered().iter().enumerate() {
        if rem_used & (1 << i) == 0 {
            restricted.add(1 << kind, 1_u8.into());
        }
    }
    let mut splits = Vec::new();
    let classes = sources.classes();
    for (i, c) in classes.iter().enumerate() {
        if c.is_twin() {
            continue;
        }
        // Remaining untapped sources in this class; saturating at 0 means none left.
        let avail = c
            .count()
            .saturating_sub(taps[i])
            .saturating_sub(c.twin().map_or(0, |tw| taps[usize::from(tw)]));
        if avail == 0 {
            continue;
        }
        if c.is_restricted() {
            restricted.add(c.kinds, (u16::from(c.amount) * u16::from(avail)).into());
        } else if let Some(tw) = c.twin() {
            let other = &classes[usize::from(tw)];
            if other.is_restricted() {
                // A permanent with both unrestricted and restricted mana abilities, as Cavern
                // of Souls: tapped for the first, its mana may pay a price; tapped for the
                // second, only the cost, which either's mana pays (see CR 106.6).
                let (kinds, amount) =
                    super::sources::capacity(c.kinds, c.amount, Some((other.kinds, other.amount)));
                splits.push(Split {
                    plain: (c.kinds, c.amount),
                    either: (kinds, amount),
                    avail,
                });
            } else {
                let (kinds, amount) =
                    super::sources::capacity(c.kinds, c.amount, Some((other.kinds, other.amount)));
                base.add(kinds, (u16::from(amount) * u16::from(avail)).into());
            }
        } else {
            base.add(c.kinds, (u16::from(c.amount) * u16::from(avail)).into());
        }
    }
    if splits.is_empty()
        && let Some(pays) = payability::pays_with_free_sources(
            &base,
            &restricted,
            &sources.extras,
            extra_used,
            cost,
        )
    {
        return Ok(pays);
    }
    // A permanent whose mana abilities all lack a price is tapped up front: more mana never
    // makes a cost unpayable, and what it makes may pay a price (except the restricted part of
    // a restricted ability, which pays only the cost). Only the order of priced activations
    // matters, so the search below tries orders of those alone. Each starting state is one way
    // of choosing what those permanents make, kept once.
    let mut used = *extra_used;
    let mut starts = BTreeSet::from([(base, restricted)]);
    for (i, extra) in sources.extras.iter().enumerate() {
        // Remaining unused activations in this extra class; saturating at 0 means none left.
        let left = extra.count.saturating_sub(used[i]);
        if left == 0 || extra.activations.iter().any(|a| !a.price.is_zero()) {
            continue;
        }
        let mut outcomes = BTreeSet::new();
        for act in &extra.activations {
            act.each_units_split(&RichSupply::NONE, &RichSupply::NONE, &mut |u, r| {
                outcomes.insert((u, r));
                Ok(true)
            })?;
        }
        for _ in 0..left {
            starts = starts
                .iter()
                .flat_map(|(start_u, start_r)| {
                    outcomes.iter().map(move |(made_u, made_r)| {
                        (add_units(start_u, made_u), add_units(start_r, made_r))
                    })
                })
                .collect();
        }
        used[i] = extra.count;
    }
    for (start_u, start_r) in starts {
        if split_pays(&start_u, &start_r, &splits, used, &sources.extras, cost)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The members of a class with a restricted twin class ([`super::sources::Class::twin`]): how
/// many are untapped, and the kinds and amount of mana one makes tapped for its unrestricted
/// mana, which may pay a price, and for either, which pays only the cost.
struct Split {
    plain: (u8, u8),
    either: (u8, u8),
    avail: u8,
}

/// [`pays_dfs`] for each way of dividing the members of each of `splits` between mana that may
/// pay a price, added to `base`, and mana that pays the cost, added to `restricted`.
fn split_pays<L: Layout>(
    base: &RichSupply,
    restricted: &RichSupply,
    splits: &[Split],
    used: [u8; CLASSES],
    extras: &[Extra<L>],
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
) -> Result<bool, Full> {
    let Some((split, rest)) = splits.split_first() else {
        let mut seen: BTreeSet<([u8; CLASSES], RichSupply, RichSupply)> = BTreeSet::new();
        return pays_dfs(base, restricted, used, extras, cost, &mut seen);
    };
    for n in 0..=split.avail {
        let mut base = *base;
        let mut restricted = *restricted;
        base.add(
            split.plain.0,
            (u16::from(split.plain.1) * u16::from(n)).into(),
        );
        restricted.add(
            split.either.0,
            (u16::from(split.either.1) * u16::from(split.avail - n)).into(),
        );
        if split_pays(&base, &restricted, rest, used, extras, cost)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn add_units(a: &RichSupply, b: &RichSupply) -> RichSupply {
    let mut sum = *a;
    for (kinds, n) in b.nonempty() {
        sum.add(kinds, n);
    }
    sum
}

fn pays_dfs<L: Layout>(
    pool: &RichSupply,
    restricted: &RichSupply,
    used: [u8; CLASSES],
    extras: &[Extra<L>],
    cost: ManaCost<impl beryl_kernel::UnsignedNumber>,
    seen: &mut BTreeSet<([u8; CLASSES], RichSupply, RichSupply)>,
) -> Result<bool, Full> {
    if add_units(pool, restricted).pays(cost) {
        return Ok(true);
    }
    if !seen.insert((used, *pool, *restricted)) {
        return Ok(false);
    }
    for (i, extra) in extras.iter().enumerate() {
        if used[i] >= extra.count {
            continue;
        }
        let mut next_used = used;
        next_used[i] += 1;
        for act in &extra.activations {
            if !act.price.is_zero() && !pool.pays(act.price) {
                continue;
            }
            let exhausted = each_units_payment(pool, act.price, &mut |left| {
                act.each_units_split(&left, restricted, &mut |next_pool, next_restricted| {
                    Ok(!pays_dfs(
                        &next_pool,
                        &next_restricted,
                        next_used,
                        extras,
                        cost,
                        seen,
                    )?)
                })
            })?;
            if !exhausted {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn each_units_payment<N: Number>(
    pool: &Units<N>,
    price: ManaCost,
    f: &mut impl FnMut(Units<N>) -> Result<bool, Full>,
) -> Result<bool, Full> {
    let total = price.total(0);
    if total == 0 {
        return f(*pool);
    }
    let buckets: Vec<(u8, N)> = pool.nonempty().collect();
    let mut counts = vec![N::ZERO; buckets.len()];
    choose_units_payment(&buckets, 0, total, price, &mut counts, pool, f)
}

fn choose_units_payment<N: Number>(
    buckets: &[(u8, N)],
    at: usize,
    left: u32,
    price: ManaCost,
    counts: &mut [N],
    pool: &Units<N>,
    f: &mut impl FnMut(Units<N>) -> Result<bool, Full>,
) -> Result<bool, Full> {
    if left == 0 {
        let mut spent = Units::<N>::NONE;
        for (&(kinds, _), &n) in buckets.iter().zip(counts.iter()) {
            if !n.is_zero() {
                spent.add(kinds, n);
            }
        }
        if !spent.pays(price) {
            return Ok(true);
        }
        let mut rem = *pool;
        for (&(kinds, _), &n) in buckets.iter().zip(counts.iter()) {
            if !n.is_zero() {
                rem.take(kinds, n);
            }
        }
        return f(rem);
    }
    if at == buckets.len() {
        return Ok(true);
    }
    let avail = buckets[at].1.to_i64().unsigned_abs();
    let max_take = u32::try_from(avail.min(left.into())).expect("bounded by the cost");
    for n in 0..=max_take {
        counts[at] = N::try_from_i64(n.into()).expect("bounded by the mana bucket");
        if !choose_units_payment(buckets, at + 1, left - n, price, counts, pool, f)? {
            counts[at] = N::ZERO;
            return Ok(false);
        }
    }
    counts[at] = N::ZERO;
    Ok(true)
}

/// Carries out a rich plan's sequence inside the payment's event group (`mana::pay`).
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn pay<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    sources: &Sources<L>,
    plan: &Plan<L>,
    seq: &Sequence<L::Mana>,
    paying: Paying<L>,
) -> Result<[L::Mana; KINDS], Full> {
    let mut spent = seq.final_spend;
    if plan.remembered != 0 {
        for (i, &(at, kind, _)) in sources.remembered().iter().enumerate().rev() {
            if plan.remembered & (1 << i) != 0 {
                remembered::spend(s, t, player, usize::from(at), paying)?;
                spent[usize::from(kind)] = spent[usize::from(kind)].checked_add(1).ok_or(Full)?;
            }
        }
    }
    let human = s.profile().taps_mana == Some(player);
    let mut class_used = [0usize; CLASSES];
    let mut class_slots: Vec<Vec<L::Slot>> = Vec::with_capacity(sources.classes().len());
    for (i, c) in sources.classes().iter().enumerate() {
        let slots = if human {
            human_taps(s, c.members, c.count(), plan.taps[i])?
        } else {
            s.mana_payment_sources(c.members, plan.taps[i])?
        };
        class_slots.push(slots.as_slice().to_vec());
    }
    for &(ci, color_ix) in &seq.plain {
        let ci = usize::from(ci);
        let c = &sources.classes()[ci];
        let slot = class_slots[ci][class_used[ci]];
        class_used[ci] += 1;
        let color = ManaColor::ALL[usize::from(color_ix)];
        if c.is_restricted() {
            activate_restricted(s, t, sink, tapped_source(s, slot), color)?;
            let last = s.player(player).remembered_mana().len() - 1;
            remembered::spend(s, t, player, last, paying)?;
            spent[usize::from(color_ix)] = spent[usize::from(color_ix)]
                .checked_add(c.amount.into())
                .ok_or(Full)?;
        } else {
            activate_consuming(s, t, sink, tapped_source(s, slot), color, c.is_consumed())?;
        }
    }
    let mut extra_counts = [0u8; CLASSES];
    for step in &seq.steps {
        extra_counts[usize::from(step.extra)] += 1;
    }
    let mut extra_slots: Vec<Vec<L::Slot>> = Vec::with_capacity(sources.extras.len());
    for (i, e) in sources.extras.iter().enumerate() {
        let slots = if human {
            human_taps(s, e.members, e.count, extra_counts[i])?
        } else {
            s.mana_payment_sources(e.members, extra_counts[i])?
        };
        extra_slots.push(slots.as_slice().to_vec());
    }
    let mut extra_used = [0usize; CLASSES];
    let mut rem_spend = seq.restricted_spend;
    for step in &seq.steps {
        let ei = usize::from(step.extra);
        let slot = extra_slots[ei][extra_used[ei]];
        extra_used[ei] += 1;
        let act = &sources.extras[ei].activations[usize::from(step.activation)];
        let before_rem = s.player(player).remembered_mana().len();
        activate_extra_step(
            s,
            t,
            sink,
            player,
            slot,
            act,
            step.price_spend,
            step.made,
            step.restricted_made,
        )?;
        if act.restricted {
            let after_rem = s.player(player).remembered_mana().len();
            for at in (before_rem..after_rem).rev() {
                let k = s.player(player).remembered_mana()[at].color.index();
                if rem_spend[k] > 0 {
                    remembered::spend(s, t, player, at, paying)?;
                    rem_spend[k] -= 1;
                    spent[k] = spent[k].checked_add(1).ok_or(Full)?;
                }
            }
        }
    }
    debug_assert_eq!(rem_spend, [0; KINDS]);
    for (k, &n) in seq.final_spend.iter().enumerate() {
        if n > 0 {
            s.spend_mana(
                player,
                ManaColor::ALL[k],
                L::Mana::try_from_i64(n.into()).ok_or(Full)?,
            );
        }
    }
    debug_assert_eq!(s.player(player).mana().amounts(), plan.left);
    spent_amounts::<L>(spent)
}

fn spent_amounts<L: Layout>(spent: [u32; KINDS]) -> Result<[L::Mana; KINDS], Full> {
    let mut amounts = [L::Mana::ZERO; KINDS];
    for (amount, used) in amounts.iter_mut().zip(spent) {
        *amount = L::Mana::try_from_i64(used.into()).ok_or(Full)?;
    }
    Ok(amounts)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn activate_extra_step<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
    act: &RichActivation<L::Mana>,
    price_spend: [u32; KINDS],
    made: [L::Mana; KINDS],
    restricted_made: [L::Mana; KINDS],
) -> Result<(), Full> {
    for (k, &n) in price_spend.iter().enumerate() {
        if n > 0 {
            s.spend_mana(
                player,
                ManaColor::ALL[k],
                L::Mana::try_from_i64(n.into()).ok_or(Full)?,
            );
        }
    }
    let permanent = tapped_source(s, slot);
    let has_changes =
        act.ability.is_none() && t.can(Capability::ManaChanges) && s.has_mana_changes();
    let changes = if has_changes {
        super::changes::matching(s, t, slot)?
    } else {
        super::changes::MatchingChanges::default()
    };
    let ability = act.ability.map(|id| {
        s.abilities(t, slot)
            .find(|&(candidate, _)| candidate == id)
            .map(|(_, a)| a)
            .expect("activated mana ability")
    });
    let (card, face) = s.definition(slot).record(t);
    if ability.is_none_or(|a| a.cost().does(crate::card::CostAction::Tap)) {
        event::set_tapped(s, t, sink, permanent, true)?;
    }
    if act.consumed {
        event::move_one(
            s,
            t,
            sink,
            slot,
            crate::state::Zone::Graveyard,
            event::Reason::Sacrifice,
        )?;
    }
    let source: crate::state::ObjectRef<L> = permanent.into();
    match ability {
        None => {
            let color_ix = act.terms()[0].kinds.trailing_zeros() as usize;
            let color = ManaColor::ALL[color_ix];
            let intrinsic = &INTRINSIC_MANA[color_ix];
            let activation = || PendingTrigger {
                of: AbilityRef {
                    source: Some(source),
                    controller: player.into(),
                    ability: TriggeredAbility::own(AbilityIx::new(u8::MAX)),
                    card,
                    face,
                },
                ..PendingTrigger::default()
            };
            if changes.multiplier > 1 {
                crate::interpret::mana_ability_multiplied(
                    s,
                    t,
                    sink,
                    activation,
                    intrinsic,
                    color,
                    changes.multiplier,
                    None,
                )?;
            } else {
                crate::interpret::mana_ability(s, t, sink, activation, intrinsic, color, None)?;
            }
            if has_changes {
                if let Ok(extra) = changes.add_for_single_color(color) {
                    super::changes::add_extra(s, sink, permanent, player, extra)?;
                } else {
                    // The fixed and type-produced additions can total more than one event holds.
                    super::changes::add_extra(s, sink, permanent, player, changes.fixed)?;
                    let added = s.add_mana(player, Some(source), color, changes.type_produced)?;
                    sink.note_from(Some(source), added);
                }
            }
            Ok(())
        }
        Some(ability) => {
            crate::coverage::hit(ability);
            if act.restricted {
                for (k, &n) in restricted_made.iter().enumerate() {
                    for _ in 0..n.to_u32() {
                        remembered::add(s, t, sink, permanent, ability, ManaColor::ALL[k])?;
                    }
                }
            }
            for (k, &n) in made.iter().enumerate() {
                let mut left = n.to_u32();
                // Mana events record at most a byte each, even in a large game.
                while left > 0 {
                    let amount = u8::try_from(left).unwrap_or(u8::MAX);
                    let added = s.add_mana(player, Some(source), ManaColor::ALL[k], amount)?;
                    sink.note_from(Some(source), added);
                    left -= u32::from(amount);
                }
            }
            crate::continuous::layers::refresh(s, t, sink)
        }
    }
}

/// Enumerates concrete ways to pay `price` from `pool` alone.
pub(super) fn each_pool_payment<N: beryl_kernel::UnsignedNumber>(
    pool: [N; KINDS],
    price: ManaCost,
    f: &mut impl FnMut([u32; KINDS], [N; KINDS]) -> Result<bool, Full>,
) -> Result<bool, Full> {
    let total = price.total(0);
    if total == 0 {
        return f([0; KINDS], pool);
    }
    let mut spend = [0u32; KINDS];
    choose_pool_payment(pool, 0, total, price, &mut spend, f)
}

fn choose_pool_payment<N: beryl_kernel::UnsignedNumber>(
    pool: [N; KINDS],
    k: usize,
    left: u32,
    price: ManaCost,
    spend: &mut [u32; KINDS],
    f: &mut impl FnMut([u32; KINDS], [N; KINDS]) -> Result<bool, Full>,
) -> Result<bool, Full> {
    if left == 0 {
        if !amounts_pay(*spend, price) {
            return Ok(true);
        }
        let mut after = pool;
        for (a, &s) in after.iter_mut().zip(spend.iter()) {
            *a -= N::try_from_i64(s.into()).expect("bounded by the pool");
        }
        return f(*spend, after);
    }
    if k == KINDS {
        return Ok(true);
    }
    let max_n = pool[k].to_u32().min(left);
    for n in (0..=max_n).rev() {
        spend[k] = n;
        if !choose_pool_payment(pool, k + 1, left - n, price, spend, f)? {
            spend[k] = 0;
            return Ok(false);
        }
    }
    spend[k] = 0;
    Ok(true)
}
