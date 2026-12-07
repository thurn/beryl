//! Tapping and paying: carrying out a plan or a manual choice.
//!
//! Implements: CR 605.3

use beryl_kernel::{Number as _, UnsignedNumber};

use crate::bitboard::Bitboard;
use crate::card::{
    Ability, AbilityIx, CostAction, FaceAbility, FaceIx, Hybrid, INTRINSIC_MANA, ManaColor,
    ManaCost, ObjectAbility, Types,
};
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Queue, Table};
use crate::replacement::event::{self, Sink};
use crate::state::{AbilityRef, PendingTrigger, State, TriggeredAbility, Zone, ZoneKey};
use crate::table::{Capability, GameTable, is_instant_mana, is_sacrificed, is_simple};
use beryl_kernel::reference::Permanent;

use super::KINDS;
use super::colors;
use super::remembered::{self, Paying};
use super::solver::{Plan, PlanRef, lowest_kind, spent_by_class};
use super::sources::{Class, Sources, allowed};
use super::units::fixed_units;

/// Pays `cost` by `plan`: activates the mana abilities of its sources and spends their mana.
///
/// See [CR 601.2g](https://yawgatog.com/resources/magic-rules/#R6012g): "If the total cost
/// includes a mana payment, the player then has a chance to activate mana abilities ... Mana
/// abilities must be activated before costs are paid."
///
/// See [CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h): "The player pays the
/// total cost. ... Partial payments are not allowed." So the events of the payment, each
/// source's tap and the mana it makes, are kept as one group: the cost is paid or it is not.
///
/// Returns how much of each kind of mana it spent, by [`ManaColor`] index.
#[allow(clippy::too_many_arguments)]
pub fn pay<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber>,
    exclude: Bitboard<L::Slot>,
    plan: PlanRef<'_, L>,
    paying: Paying<L>,
) -> Result<[L::Mana; KINDS], Full> {
    let sources = Sources::of(s, t, player, exclude, paying)?;
    pay_from_sources(s, t, sink, player, cost, &sources, plan, paying)
}

/// Carries out a plan using the same source classes that selected it. A caller previewing
/// the plan on a copy of its starting position can reuse those classes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pay_from_sources<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber>,
    sources: &Sources<L>,
    plan: PlanRef<'_, L>,
    paying: Paying<L>,
) -> Result<[L::Mana; KINDS], Full> {
    sink.together();
    let paid = pay_whole(s, t, sink, player, cost, sources, plan, paying);
    sink.apart();
    paid
}

/// One unit of a payment: `n` mana, all of one kind among `kinds`, from `from`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Unit<S, N> {
    kinds: u8,
    n: N,
    from: From<S>,
}

/// Where a unit of a payment comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum From<S> {
    /// Floating mana.
    #[default]
    Pool,
    /// The mana that remembers at this place in the pool.
    Remembered(u8),
    /// This source's unrestricted mana ability.
    Tap(S),
    /// This source's mana ability that sacrifices it, of a class the plan consumes.
    Consumed(S),
    /// This source's restricted mana ability.
    Restricted(S),
    /// The mana ability of this card in the payer's hand, which exiles it (`mana::hand`).
    Hand(S),
}

/// [`pay`], inside the group it opens.
#[allow(clippy::too_many_arguments)]
fn pay_whole<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber>,
    sources: &Sources<L>,
    plan: PlanRef<'_, L>,
    paying: Paying<L>,
) -> Result<[L::Mana; KINDS], Full> {
    if let Some(sequence) = plan.sequence {
        return super::rich::pay(s, t, sink, player, sources, plan.plan, sequence, paying);
    }
    let plan = plan.plan;
    if sources.has_memory() {
        return pay_with_memory(s, t, sink, player, cost, plan, paying, sources);
    }
    pay_units::<L, false>(s, t, sink, player, cost, plan, paying, sources)
}

/// [`pay_whole`] where the plan may spend mana that remembers or tap a source for restricted
/// mana ([`Sources::has_memory`]). Out of line: only a game whose cards make such mana has one.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn pay_with_memory<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber>,
    plan: &Plan<L>,
    paying: Paying<L>,
    sources: &Sources<L>,
) -> Result<[L::Mana; KINDS], Full> {
    pay_units::<L, true>(s, t, sink, player, cost, plan, paying, sources)
}

/// Taps and spends what `plan` pays `cost` with. With `MEMORY`, each unit says where it comes
/// from, so that restricted mana is spent as such and gives the spell its rider; without it,
/// the plan spends no such mana and none is looked for.
#[inline]
#[allow(clippy::too_many_arguments)]
fn pay_units<L: Layout, const MEMORY: bool>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    cost: ManaCost<impl UnsignedNumber>,
    plan: &Plan<L>,
    paying: Paying<L>,
    sources: &Sources<L>,
) -> Result<[L::Mana; KINDS], Full> {
    let human = s.profile().taps_mana == Some(player);
    let mut units: L::Queue<Unit<L::Slot, L::Mana>, 64> = Default::default();
    units_of::<L, MEMORY>(sources, cost, plan, &mut units, |c, n| {
        match (c.is_hand(), human) {
            (true, _) => super::hand::members::<L>(c.members, n),
            (false, true) => human_taps(s, c.members, c.count(), n),
            (false, false) => s.mana_payment_sources(c.members, n),
        }
    })?;
    let mut kinds = Default::default();
    if plan.colors & colors::CHOSEN == 0 {
        assign::<L, MEMORY>(cost, units.as_slice(), &mut kinds)?;
    } else {
        assign_colors::<L>(cost, units.as_slice(), plan.colors, &mut kinds)?;
    }
    if MEMORY {
        // The mana that remembers first, from the last in the pool, so that the places of the
        // rest hold; a restricted source's mana is the last in the pool as it is spent.
        for unit in units.iter().rev() {
            if let From::Remembered(at) = unit.from {
                remembered::spend(s, t, player, usize::from(at), paying)?;
            }
        }
    }
    let mut spent = [L::Mana::ZERO; KINDS];
    for (unit, &kind) in units.iter().zip(kinds.iter()) {
        let kind = kind.unwrap_or_else(|| lowest_kind(unit.kinds));
        let color = ManaColor::ALL[kind];
        spent[kind] = spent[kind].checked_add(unit.n).ok_or(Full::here())?;
        match unit.from {
            From::Remembered(_) => {}
            From::Restricted(slot) => {
                spend_restricted(s, t, sink, player, slot, color, unit.n.to_u64(), paying)?;
            }
            From::Tap(slot) | From::Consumed(slot) => {
                let consume = matches!(unit.from, From::Consumed(_));
                activate_consuming(s, t, sink, tapped_source(s, slot), color, consume)?;
                s.spend_mana(player, color, unit.n);
            }
            From::Hand(slot) => super::hand::spend(s, t, sink, player, slot, color, unit.n)?,
            From::Pool => s.spend_mana(player, color, unit.n),
        }
    }
    debug_assert_eq!(s.player(player).mana().amounts(), plan.left);
    Ok(spent)
}

/// Taps the source in `slot` for its restricted mana of the kind `color` and spends `n` of it
/// on what `paying` is for. Its mana is the last in the pool: the rest floats with its
/// restriction (see CR 106.6).
#[allow(clippy::too_many_arguments)]
fn spend_restricted<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
    color: ManaColor,
    n: u64,
    paying: Paying<L>,
) -> Result<(), Full> {
    activate_as::<L, true>(s, t, sink, tapped_source(s, slot), color, false)?;
    for _ in 0..n {
        let last = s.player(player).remembered_mana().len() - 1;
        remembered::spend(s, t, player, last, paying)?;
    }
    Ok(())
}

/// Pushes onto `units` the units `plan` pays `cost` with, in the order [`assign`] reads them:
/// its floating mana, its mana that remembers and the mana of the sources it taps, `members`
/// naming the sources a class taps given the class and how many of them.
// Inline in each payment. It fills the caller's queue: returning one inside a `Result` cost the
// rollout benchmark a quarter of a million instructions in moves.
#[allow(clippy::inline_always)]
#[inline(always)]
fn units_of<L: Layout, const MEMORY: bool>(
    sources: &Sources<L>,
    cost: ManaCost<impl UnsignedNumber>,
    plan: &Plan<L>,
    units: &mut L::Queue<Unit<L::Slot, L::Mana>, 64>,
    mut members: impl FnMut(&Class<L>, u8) -> Result<L::Queue<L::Slot, 64>, Full>,
) -> Result<(), Full> {
    let total = cost.total(0);
    let must: u64 = plan.spend.iter().map(|&n| n.to_u64()).sum::<u64>()
        + u64::from(plan.remembered.count_ones()) * u64::from(MEMORY)
        + sources
            .classes()
            .iter()
            .zip(plan.taps.iter())
            .filter(|(c, _)| c.amount == 1)
            .map(|(_, &n)| u64::from(n))
            .sum::<u64>();
    let fixed = fixed_units::<L, MEMORY>(sources, plan);
    let rem = u32::try_from(total - must).unwrap_or(u32::MAX);
    let (spent, _) = spent_by_class(sources, plan, rem, cost, fixed);
    push_pool::<L>(units, plan.spend)?;
    if MEMORY {
        for (i, &(at, kind, _)) in sources.remembered().iter().enumerate() {
            if plan.remembered & (1 << i) != 0 {
                units.push(Unit {
                    kinds: 1 << kind,
                    n: L::Mana::ONE,
                    from: From::Remembered(at),
                })?;
            }
        }
    }
    let classes = sources.classes().iter().enumerate();
    for (i, c) in classes.filter(|(i, _)| plan.taps[*i] != 0) {
        let tapped = members(c, plan.taps[i])?;
        let from = |slot| match (MEMORY && c.is_restricted(), c.is_consumed()) {
            (true, _) => From::Restricted(slot),
            (false, true) if c.is_hand() => From::Hand(slot),
            (false, true) => From::Consumed(slot),
            (false, false) => From::Tap(slot),
        };
        if c.amount == 1 {
            for &slot in tapped.iter() {
                let (kinds, from) = (c.kinds, from(slot));
                units.push(Unit {
                    kinds,
                    n: L::Mana::ONE,
                    from,
                })?;
            }
        } else {
            // Spread the spent units as `spent_by_class` counted them.
            let mut rest = spent[i];
            for (j, &slot) in tapped.iter().enumerate() {
                let later =
                    u32::try_from(tapped.len() - j - 1).expect("at most a class of sources");
                let here = (rest - later).min(u32::from(c.amount));
                let n = u8::try_from(here).unwrap_or(c.amount);
                let (kinds, from) = (c.kinds, from(slot));
                units.push(Unit {
                    kinds,
                    n: n.into(),
                    from,
                })?;
                rest -= here;
            }
        }
    }
    Ok(())
}

/// Each set of colors `plan`'s mana can pay `cost` with ([`colors::choices`]), for a spell that
/// reads the number of colors spent.
#[cold]
#[inline(never)]
pub(super) fn color_choices<L: Layout>(
    sources: &Sources<L>,
    cost: ManaCost<impl UnsignedNumber>,
    plan: &Plan<L>,
) -> Result<u32, Full> {
    let anywhere = |_: &Class<L>, n: u8| {
        let mut slots: L::Queue<L::Slot, 64> = Default::default();
        for _ in 0..n {
            slots.push(L::Slot::default())?;
        }
        Ok(slots)
    };
    let mut units: L::Queue<Unit<L::Slot, L::Mana>, 64> = Default::default();
    if sources.has_memory() {
        units_of::<L, true>(sources, cost, plan, &mut units, anywhere)?;
    } else {
        units_of::<L, false>(sources, cost, plan, &mut units, anywhere)?;
    }
    let p = |u: &Unit<_, L::Mana>| (u.kinds, u.n.to_u32_saturating());
    let units: Vec<_> = units.iter().map(p).collect();
    Ok(colors::choices(cost, &units))
}

/// [`assign`] for a plan whose colors were chosen: each unit is spent as the kind that gives
/// the payment exactly the plan's colors ([`colors::assign`]).
#[cold]
#[inline(never)]
fn assign_colors<L: Layout>(
    cost: ManaCost<impl UnsignedNumber>,
    units: &[Unit<L::Slot, L::Mana>],
    colors: u8,
    kinds: &mut L::Queue<Option<usize>, 64>,
) -> Result<(), Full> {
    let p = |u: &Unit<_, L::Mana>| (u.kinds, u.n.to_u32_saturating());
    let pairs: Vec<_> = units.iter().map(p).collect();
    let picks = colors::assign(cost, &pairs, colors & colors::COLORS)
        .expect("the solver offered only colors the plan's mana can pay with");
    for kind in picks {
        kinds.push(Some(kind))?;
    }
    Ok(())
}

/// For a wide payment, a pool bucket can be kept together because all of its mana is
/// the same color. Small keeps its original unit order.
#[inline]
fn push_pool<L: Layout>(
    units: &mut L::Queue<Unit<L::Slot, L::Mana>, 64>,
    spend: [L::Mana; KINDS],
) -> Result<(), Full> {
    for (k, &n) in spend.iter().enumerate() {
        if n.is_zero() {
            continue;
        }
        if std::mem::size_of::<L::Mana>() == 1 {
            for _ in 0..n.to_u64() {
                units.push(Unit {
                    kinds: 1 << k,
                    n: L::Mana::ONE,
                    from: From::Pool,
                })?;
            }
        } else {
            units.push(Unit {
                kinds: 1 << k,
                n,
                from: From::Pool,
            })?;
        }
    }
    Ok(())
}

/// The source in `slot`, which a payment's plan or option names from the battlefield as it is.
pub(super) fn tapped_source<L: Layout>(s: &State<L>, slot: L::Slot) -> Permanent<L> {
    s.permanent_at(slot)
        .expect("a mana source on the battlefield")
}

/// The `n` members of a source class (`members`, of size `count`) the human's payment taps:
/// its creatures last, free to attack or block as long as they can ([`Outlook`]).
#[cold]
#[inline(never)]
pub(super) fn human_taps<L: Layout>(
    s: &State<L>,
    members: Bitboard<L::Slot>,
    count: u8,
    n: u8,
) -> Result<L::Queue<L::Slot, 64>, Full> {
    let mut v = s.mana_payment_sources(members, count)?;
    v.as_mut_slice()
        .sort_by_key(|&m| s.derived(m).types.intersects(Types::CREATURE));
    while v.len() > usize::from(n) {
        v.pop();
    }
    Ok(v)
}

/// One augmenting-path step of [`assign`]: finds a unit slot for symbol `sym`, each symbol
/// the kinds that may pay it.
fn augment<S: SlotId, N>(
    sym: usize,
    symbols: &[u8],
    slots: &[usize],
    units: &[Unit<S, N>],
    owner: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    for (j, &u) in slots.iter().enumerate() {
        if units[u].kinds & symbols[sym] == 0 || seen[j] {
            continue;
        }
        seen[j] = true;
        let free = match owner[j] {
            None => true,
            Some(other) => augment(other, symbols, slots, units, owner, seen),
        };
        if free {
            owner[j] = Some(sym);
            return true;
        }
    }
    false
}

/// Assigns the colored, colorless and hybrid symbols of `cost` to units, each unit paying
/// its `n` symbols of one kind. `kinds` gets the kind each unit is spent
/// as, or `None` where it pays only generic mana. A unit that pays a hybrid symbol is spent as
/// one of the symbol's colors that it makes (see CR 107.4e). Kuhn's augmenting paths over the
/// few symbols a cost has. `MEMORY` names [`pay_with_memory`]'s copy apart from
/// [`pay_whole`]'s, so that each is inlined into its one caller.
fn assign<L: Layout, const MEMORY: bool>(
    cost: ManaCost<impl UnsignedNumber>,
    units: &[Unit<L::Slot, L::Mana>],
    kinds: &mut L::Queue<Option<usize>, 64>,
) -> Result<(), Full> {
    // Each symbol as the kinds that may pay it.
    let mut symbols: L::Queue<u8, 64> = Default::default();
    for (k, &n) in cost.symbols.iter().enumerate() {
        for _ in 0..n {
            symbols.push(1 << k)?;
        }
    }
    if !cost.hybrid.is_empty() {
        push_hybrid::<L>(cost.hybrid, &mut symbols)?;
    }
    // A unit of several mana pays as many symbols, all of one kind: split it into slots.
    let mut slots: L::Queue<usize, 64> = Default::default();
    for (u, unit) in units.iter().enumerate() {
        for _ in 0..unit.n.to_usize().min(symbols.len()) {
            slots.push(u)?;
        }
    }
    let mut owner: L::Queue<Option<usize>, 64> = Default::default();
    let mut seen: L::Queue<bool, 64> = Default::default();
    for _ in 0..slots.len() {
        owner.push(None)?;
        seen.push(false)?;
    }
    for sym in 0..symbols.len() {
        seen.as_mut_slice().fill(false);
        let matched = augment(
            sym,
            symbols.as_slice(),
            slots.as_slice(),
            units,
            owner.as_mut_slice(),
            seen.as_mut_slice(),
        );
        debug_assert!(matched, "a plan the solver accepted pays every symbol");
    }
    for (u, unit) in units.iter().enumerate() {
        let kind = slots
            .iter()
            .zip(owner.iter())
            .find(|&(&slot_unit, o)| slot_unit == u && o.is_some())
            .map(|(_, o)| lowest_kind(unit.kinds & symbols.as_slice()[o.unwrap()]));
        kinds.push(kind)?;
    }
    Ok(())
}

/// Assigns the mana spent by a fixed plan using the same symbols as in-game payment.
pub(super) fn assign_fixed(
    cost: ManaCost,
    units: impl Iterator<Item = (u8, u64)>,
) -> Result<Vec<usize>, Full> {
    let units: Vec<Unit<<crate::layout::Large as Layout>::Slot, u64>> = units
        .map(|(kinds, n)| Unit {
            kinds,
            n,
            from: From::Pool,
        })
        .collect();
    let mut colors = Vec::new();
    assign::<crate::layout::Large, false>(cost, &units, &mut colors)?;
    Ok(units
        .iter()
        .zip(colors)
        .map(|(unit, color)| color.unwrap_or_else(|| lowest_kind(unit.kinds)))
        .collect())
}

/// Pushes each hybrid symbol of a cost onto [`assign`]'s symbols, as the kinds of both its
/// halves. Out of line: a cost with none reads only that it has none.
#[cold]
#[inline(never)]
fn push_hybrid<L: Layout>(hybrid: Hybrid, symbols: &mut L::Queue<u8, 64>) -> Result<(), Full> {
    for (pair, n) in hybrid.pairs() {
        for _ in 0..n {
            symbols.push(pair)?;
        }
    }
    Ok(())
}

/// Activates a source's mana ability for one kind of mana: pays its cost and adds the mana.
///
/// [CR 605.3b](https://yawgatog.com/resources/magic-rules/#R6053b): "An activated mana
/// ability doesn't go on the stack, so it can't be targeted, countered, or otherwise
/// responded to. Rather, it resolves immediately after it is activated."
///
/// It taps for an unrestricted mana ability that makes the mana if it has one, and for its
/// restricted mana ability otherwise ([`remembered`]), whose mana remembers its restriction.
/// Of its unrestricted mana abilities, it activates one that doesn't sacrifice it if it has
/// one ([`activate_consuming`]).
pub fn activate<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    color: ManaColor,
) -> Result<(), Full> {
    activate_consuming(s, t, sink, permanent, color, false)
}

/// [`activate`], for a mana ability that sacrifices the source ([`is_sacrificed`]) if
/// `consume` and it has one that makes the mana, and for one that doesn't otherwise if it has
/// one: the source's controller chooses which of its mana abilities to activate.
pub(crate) fn activate_consuming<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    color: ManaColor,
    consume: bool,
) -> Result<(), Full> {
    activate_as::<L, false>(s, t, sink, permanent, color, consume)
}

/// [`activate`] for a source's restricted mana ability (`mana::rich`).
pub(super) fn activate_restricted<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    color: ManaColor,
) -> Result<(), Full> {
    activate_as::<L, true>(s, t, sink, permanent, color, false)
}

/// [`activate_consuming`], for the source's restricted mana ability if `RESTRICTED`.
#[allow(clippy::too_many_lines)]
fn activate_as<L: Layout, const RESTRICTED: bool>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    color: ManaColor,
    consume: bool,
) -> Result<(), Full> {
    let permanent = crate::zones::tokens::stack::split_permanent(s, permanent)?;
    let (restricted, slot) = (RESTRICTED, permanent.slot());
    let (card, face) = s.definition(slot).record(t);
    // The ability found is the permanent's own, one of a card under a merged permanent (see
    // CR 702.140e), or a plain mana ability granted or lent to it in layer 6 (see CR 613.1f).
    let find = |preferred: bool, can_tap: bool| {
        s.abilities(t, slot)
            .filter(move |&(_, a)| {
                (can_tap || !a.cost().does(CostAction::Tap))
                    && (!preferred || is_sacrificed(a) == consume)
            })
            .find_map(|(ability, a)| {
                let entry = match ability {
                    ObjectAbility::Own(i)
                        if !restricted && makes_now(s, t, slot, ability, a, color) =>
                    {
                        Some((card, face, TriggeredAbility::own(i), a))
                    }
                    ObjectAbility::Merged(..) if !restricted => {
                        merged_mana(s, t, slot, ability, color)
                    }
                    ObjectAbility::Granted(k) if !restricted => {
                        granted_mana(s, t, slot, ability, k, a, color)
                    }
                    ObjectAbility::Lent(..) if !restricted => lent_mana(s, t, slot, ability, color),
                    ObjectAbility::Own(_)
                    | ObjectAbility::Granted(_)
                    | ObjectAbility::Merged(..)
                    | ObjectAbility::Lent(..) => None,
                };
                entry.map(|entry| (entry, Some(ability)))
            })
    };
    let alternatives = t.can(Capability::SacrificeAlternative);
    let can_tap =
        !alternatives || super::sources::can_tap(s, s.controller(slot), slot, s.derived(slot));
    let intrinsic = || can_tap && s.intrinsic_mana(t, slot) & (1 << color.index()) != 0;
    // A source can have only a sacrifice ability, so fall back to it for a regular
    // mana option if there is no tap ability that makes the chosen color.
    let printed = if alternatives {
        find(true, can_tap).or_else(|| {
            if !consume && intrinsic() {
                None
            } else {
                find(false, can_tap)
            }
        })
    } else {
        find(false, true)
    };
    if printed.is_none()
        && (restricted || s.intrinsic_mana(t, slot) & (1 << color.index()) == 0)
        && let Some((_, ability)) = remembered::makes(s, t, permanent, color)
    {
        // Its only cost is {T} (see CR 602.2b, see CR 601.2h).
        let has_changes = t.can(Capability::ManaChanges) && s.has_mana_changes();
        let (multiplier, extra) = if has_changes {
            let changes = super::changes::matching(s, t, slot)?;
            (changes.multiplier, changes.add_for_single_color(color)?)
        } else {
            (1, [0; KINDS])
        };
        let controller = s.controller(slot);
        event::set_tapped(s, t, sink, permanent, true)?;
        for _ in 0..multiplier {
            remembered::add(s, t, sink, permanent, ability, color)?;
        }
        if has_changes {
            super::changes::add_extra(s, sink, permanent, controller, extra)?;
        }
        return Ok(());
    }
    // See [CR 305.6](https://yawgatog.com/resources/magic-rules/#R3056): a land of a basic land
    // type "has the intrinsic ability “{T}: Add [mana symbol],” even if the text box doesn't
    // actually contain that text". It is no ability of the face, so its activation names
    // none: the ability adds its mana with no resolution that would read one.
    let ((card, face, trigger_ability, ability), object_ability) = printed
        .or_else(|| {
            intrinsic().then(|| {
                let intrinsic = &INTRINSIC_MANA[color.index()];
                (
                    (
                        card,
                        face,
                        TriggeredAbility::own(AbilityIx::new(u8::MAX)),
                        intrinsic,
                    ),
                    None,
                )
            })
        })
        .expect("a mana ability that makes the chosen mana");
    let source = permanent.into();
    let controller = s.controller(slot);
    // The costs come first (see [CR 602.2b](https://yawgatog.com/resources/magic-rules/#R6022b)):
    // activating follows casting's steps, among them
    // see [CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h): "The player pays the
    // total cost." The hand is discarded before the source is sacrificed: the player pays a
    // cost's parts in any order, and the order changes nothing here.
    let words = object_ability
        .filter(|ability| s.changes_text() || matches!(ability, ObjectAbility::Granted(_)))
        .map(|ability| s.ability_words(slot, ability));
    let tapped = ability.cost().does(CostAction::Tap);
    let has_changes = tapped && t.can(Capability::ManaChanges) && s.has_mana_changes();
    let (multiplier, extra) = if has_changes {
        let changes = super::changes::matching(s, t, slot)?;
        (changes.multiplier, changes.add_for_single_color(color)?)
    } else {
        (1, [0; KINDS])
    };
    if tapped {
        event::set_tapped(s, t, sink, permanent, true)?;
    }
    if ability.cost().discards_hand() {
        let hand = s.zone(ZoneKey::Of(controller, Zone::Hand));
        if !hand.is_empty() {
            let entry = event::Entry::default();
            let reason = event::Reason::Discard;
            event::move_batch_by(s, t, sink, controller, hand, Zone::Graveyard, reason, entry)?;
        }
    }
    if ability.cost().does(CostAction::Sacrifice) {
        event::move_one(s, t, sink, slot, Zone::Graveyard, event::Reason::Sacrifice)?;
    }
    let activation = || PendingTrigger {
        of: AbilityRef {
            source: Some(source),
            controller: controller.into(),
            ability: trigger_ability,
            card,
            face,
        },
        ..PendingTrigger::default()
    };
    if multiplier > 1 {
        crate::interpret::mana_ability_multiplied(
            s, t, sink, activation, ability, color, multiplier, words,
        )?;
    } else {
        crate::interpret::mana_ability(s, t, sink, activation, ability, color, words)?;
    }
    if has_changes {
        super::changes::add_extra(s, sink, permanent, controller, extra)?;
    }
    Ok(())
}

/// The card, face, index and ability of `ability`, an ability of a card under the merged
/// permanent in `slot` ([`ObjectAbility::Merged`]), if it is a mana ability that makes
/// `color` now. Out of line: only a game with a card that merges has one.
#[cold]
#[inline(never)]
fn merged_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    color: ManaColor,
) -> Option<(L::Card, FaceIx, TriggeredAbility, &'static Ability)> {
    let (card, face, i, a) = s.merged_ability(t, slot, ability)?;
    makes_now(s, t, slot, ability, a, color).then_some((card, face, TriggeredAbility::own(i), a))
}

/// The card, face, ability reference and ability of a granted mana ability that makes `color`.
#[cold]
#[inline(never)]
fn granted_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    k: u8,
    a: &'static Ability,
    color: ManaColor,
) -> Option<(L::Card, FaceIx, TriggeredAbility, &'static Ability)> {
    makes_now(s, t, slot, ability, a, color).then(|| {
        let (_, row) = s.granted_row(slot, k)?;
        Some((
            row.card,
            FaceIx::FRONT,
            TriggeredAbility::of(FaceAbility::Grant(row.grant)),
            a,
        ))
    })?
}

/// The card, face, ability reference and ability of a mana ability lent to the permanent in
/// `slot` from another card ([`ObjectAbility::Lent`]) that makes `color`. Its activation names
/// the lending card's own ability, as a merged permanent's does.
#[cold]
#[inline(never)]
fn lent_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    color: ManaColor,
) -> Option<(L::Card, FaceIx, TriggeredAbility, &'static Ability)> {
    let (card, face, i, a) = s.lent_ability(t, slot, ability)?;
    makes_now(s, t, slot, ability, a, color).then_some((card, face, TriggeredAbility::own(i), a))
}

/// Whether `a`, an unrestricted mana ability of the permanent in `slot`, makes `color` and its
/// controller may activate it now ([`allowed`]).
fn makes_now<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
    color: ManaColor,
) -> bool {
    if !(is_simple(a) || is_sacrificed(a) || is_instant_mana(a)) {
        return false;
    }
    let made = a.produces();
    let words = || s.ability_words(slot, ability);
    let makes_color = made.includes(color)
        || (made == crate::card::ManaSet::NONE
            && crate::table::has_dynamic_kinds(a)
            && super::changes::dynamic_kinds(s, t, slot, a, &words()) & (1 << color.index()) != 0);
    makes_color
        && ((a.only_if_you_control().is_none() && a.condition().is_none())
            || allowed(s, t, slot, a, s.controller(slot), words))
}
