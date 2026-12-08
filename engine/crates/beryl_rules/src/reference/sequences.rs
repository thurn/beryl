//! The reference for payments that activate mana abilities in sequence: every order of the
//! mana abilities a player could activate, each paying its own price from a pool it simulates,
//! then the cost matched symbol by symbol as [`super::reference_pays`] matches it. It reads
//! each mana ability's cost and product off the cards ([`State::abilities`]) and shares no
//! code with the solver (`mana::rich`, `mana::sources`), so a disagreement between the two is
//! a bug in one of them.
//!
//! Implements: none. Checks the mana solver's sequences of mana abilities by brute force.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::bitboard::Bitboard;
use crate::card::{AbilityKind, Amount, CostAction, CostPart, Keywords, ManaCost, Timing, Types};
use crate::filter::Evaluate;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::state::{Payload, State};
use crate::table::{Capability, GameTable, is_hand_mana};
use beryl_card::{Added, Behavior, ManaChange, ManaSet, Tapped, Words};

use super::{UNITS, controls, reference_pays, spendable};
use crate::mana::Paying;

mod production;

use production::{reference_could_produce, reference_exiled_colors};

/// The most mana abilities with a price a position may have for the brute force to try every
/// order of them: past it, the position is skipped and counted in [`SKIPPED`].
const MOST_PRICED: usize = 10;

/// How many positions [`reference_sequences`] skipped for having more than [`MOST_PRICED`]
/// mana abilities with a price. Only written: no game reads it, so it changes no outcome.
pub(crate) static SKIPPED: AtomicU64 = AtomicU64::new(0);

/// One mana ability a permanent may be tapped for: its price, the mana part of its cost, and
/// each `(unrestricted, restricted)` pair of units of mana it may make, one for each way of
/// choosing the kind of a term whose units are all one kind ([`crate::card::Term::uniform`]).
/// Unrestricted units may pay later prices or the cost; restricted units pay only the cost
/// (see CR 106.6). Each unit is the set of kinds it may be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Activation {
    pub(crate) price: ManaCost,
    pub(crate) makes: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Activation {
    /// An unrestricted activation of `price` whose product is `terms`, each its kinds, how many
    /// units it makes and whether all its units are one kind.
    pub(crate) fn of(price: ManaCost, terms: &[(u8, u8, bool)]) -> Activation {
        Activation::of_split(price, terms, &[], false)
    }

    fn of_split(
        price: ManaCost,
        own_terms: &[(u8, u8, bool)],
        extra_terms: &[(u8, u8, bool)],
        restricted: bool,
    ) -> Activation {
        let mut makes = vec![(Vec::new(), Vec::new())];
        let mut push_terms = |terms: &[(u8, u8, bool)], to_restricted: bool| {
            for &(kinds, amount, uniform) in terms {
                let choices: Vec<u8> = if uniform {
                    (0..6)
                        .map(|k| 1u8 << k)
                        .filter(|k| kinds & k != 0)
                        .collect()
                } else {
                    vec![kinds]
                };
                makes = makes
                    .iter()
                    .flat_map(|(unres, res)| {
                        choices.iter().map(move |&kind| {
                            let (mut u, mut r) = (unres.clone(), res.clone());
                            let dst = if to_restricted { &mut r } else { &mut u };
                            dst.extend(std::iter::repeat_n(kind, usize::from(amount)));
                            (u, r)
                        })
                    })
                    .collect();
            }
        };
        push_terms(own_terms, restricted);
        push_terms(extra_terms, false);
        Activation { price, makes }
    }

    fn is_priced(&self) -> bool {
        !self.price.is_zero()
    }
}

/// Whether `player` can pay `cost` (X announced) for no spell by activating some of their mana
/// abilities in some order, each paying its price from the mana then in their pool, and paying
/// the cost from what is left (see [CR 605.3a]): "A player may activate an activated mana
/// ability ... whenever they are casting a spell or activating an ability that requires a mana
/// payment". `None` where a mana ability is one this
/// reference does not read yet (a cost part besides {T} and sacrificing its source, or an
/// amount that counts), where added mana or multipliers exceed the reference's byte fields,
/// where the units outgrow [`UNITS`], or where more than [`MOST_PRICED`] mana abilities have a
/// price, which [`SKIPPED`] counts.
///
/// [CR 605.3a]: https://yawgatog.com/resources/magic-rules/#R6053a
pub fn reference_sequences<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    cost: ManaCost,
) -> Option<bool> {
    reference_sequences_with(s, t, player, cost, Paying::NOTHING, Bitboard::EMPTY, &[])
}

/// [`reference_sequences`] with the restriction context for `paying`: the restricted mana that
/// it accepts pays too, both the mana that remembers in the pool and the mana of a
/// source whose mana ability makes restricted mana (see [CR 106.6]): "Some spells or abilities
/// that produce mana restrict how that mana can be spent".
///
/// Leaves out the permanents in `exclude`. Units of `spare` can pay the cost: the creatures or
/// artifacts a spell with convoke or improvise taps, and what they pay, which they pay as the
/// total cost is paid, after the mana abilities are activated (see [CR 601.2h]): "The player
/// pays the total cost."
///
/// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
pub(super) fn reference_sequences_with<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    cost: ManaCost,
    paying: Paying<L>,
    exclude: Bitboard<L::Slot>,
    spare: &[u8],
) -> Option<bool> {
    let pool = super::outlets::pool_units(s, player)?;
    let mut spare = spare.to_vec();
    if paying.reads_restrictions(t) {
        for mana in s.player(player).remembered_mana() {
            if paying.accepts(t, mana.restriction, mana.chosen_type) {
                spare.push(crate::card::ManaSet::one(mana.color).colors);
            }
        }
    }
    // A hand mana ability can pay another mana ability's price (see CR 605.3a):
    // "A player may activate an activated mana ability ... whenever they are casting a spell
    // or activating an ability that requires a mana payment".
    let mut permanents = activations(s, t, player, paying, exclude)?;
    if t.can(Capability::HandMana) {
        for &slot in s.hand_by_definition(player).as_slice() {
            if exclude.contains(slot) {
                continue;
            }
            if let Some((_, ability)) = s.abilities(t, slot).find(|&(_, a)| is_hand_mana(a)) {
                let mana = ability.produces();
                permanents.push(vec![Activation::of(
                    ManaCost::NONE,
                    &[(mana.colors, mana.amount, false)],
                )]);
            }
        }
    }
    sequences_pay_with(&pool, &permanents, cost, &spare)
}

/// The mana abilities each permanent `player` controls could activate now, read
/// from the abilities it has, with the intrinsic ones of its basic land types (see CR 305.6).
/// Restricted mana is left out unless `paying` accepts it (see CR 106.6), and so is a mana
/// ability activated only as an instant, which no payment activates, and every permanent in
/// `exclude`.
///
/// See [CR 302.6](https://yawgatog.com/resources/magic-rules/#R3026): "A creature's activated
/// ability with the tap symbol or the untap symbol in its activation cost can't be activated
/// unless the creature has been under its controller's control continuously since their most
/// recent turn began."
fn activations<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    paying: Paying<L>,
    exclude: Bitboard<L::Slot>,
) -> Option<Vec<Vec<Activation>>> {
    let mut permanents = Vec::new();
    for &slot in s.battlefield() {
        let (d, o) = (s.derived(slot), s.object(slot));
        if d.controller != player
            || exclude.contains(slot)
            || super::payment::mana_locked(s, t, player, slot)
        {
            continue;
        }
        let can_tap = !(o.is_tapped()
            || (d.types.intersects(Types::CREATURE)
                && o.is_summoning_sick()
                && !d.keywords.contains(Keywords::HASTE)));
        let (extra_terms, type_produced, multiplier, replacements) = if can_tap {
            live_mana_changes(s, t, slot)?
        } else {
            (Vec::new(), 0, 1, Vec::new())
        };
        let intrinsic = if can_tap {
            s.intrinsic_mana(t, slot)
        } else {
            0
        };
        let mut options: Vec<Activation> = (0..6)
            .map(|k| 1u8 << k)
            .filter(|k| intrinsic & k != 0)
            .map(|k| {
                let mut terms =
                    Vec::with_capacity(1 + extra_terms.len() + usize::from(type_produced > 0));
                terms.push((k, multiplier, false));
                terms.extend_from_slice(&extra_terms);
                if type_produced > 0 {
                    terms.push((k, type_produced, false));
                }
                Activation::of(ManaCost::NONE, &terms)
            })
            .collect();
        for (ability, a) in s.abilities(t, slot) {
            let words = s.ability_words(slot, ability);
            if a.kind() != AbilityKind::Mana
                || (!can_tap && a.cost().does(CostAction::Tap))
                || a.timing() == Timing::AsInstant
                || super::outlets::is_outlet(a)
                || !spendable(s, t, paying, slot, a)
                || !controls(s, t, player, slot, a, &words)
            {
                continue;
            }
            options.push(activation_on(
                s,
                t,
                slot,
                a,
                &extra_terms,
                type_produced,
                multiplier,
                &replacements,
                words,
            )?);
        }
        if !options.is_empty() {
            permanents.push(options);
        }
    }
    Some(permanents)
}

pub(super) type ReferenceChanges = (Vec<(u8, u8, bool)>, u8, u8, Vec<(u8, ManaSet)>);

/// Reads fixed additions, same-type additions, multipliers, and replacements independently
/// of the engine's solver. Counts beyond the reference's byte representation are skipped.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the source card's printed face to look up the ChangeMana instruction data"
)]
pub(super) fn live_mana_changes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<ReferenceChanges> {
    let mut terms = Vec::new();
    let mut type_produced = 0u8;
    let mut multiplier = 1u8;
    let mut replacements = Vec::new();
    let is_land = s.derived(slot).types.intersects(Types::LAND);
    let tapped_controller = s.controller(slot);
    let mut record = |added: Added| {
        match added {
            Added::Of(mana) => terms.push((mana.colors, mana.amount, false)),
            Added::TypeProduced => type_produced = type_produced.checked_add(1)?,
        }
        Some(())
    };
    for entry in s.effects() {
        let Payload::Mana(effect) = entry.payload else {
            continue;
        };
        let face = t.def(entry.source).face(effect.face);
        let ability = &face.abilities[effect.ability.index()];
        let Behavior::Data(root) = ability.body() else {
            continue;
        };
        let Some(change) = root.mana_change_at(effect.part) else {
            continue;
        };
        let words = Words::of_changes(effect.colors, effect.lands);
        match *change {
            ManaChange::Adds {
                tapped: Tapped::A(filter),
                added,
            } if filter.matches(s, t, slot, effect.controller, &words) => record(added)?,
            ManaChange::Adds {
                tapped: Tapped::Your(filter),
                added,
            } if tapped_controller == effect.controller
                && filter.matches(s, t, slot, effect.controller, &words) =>
            {
                record(added)?;
            }
            ManaChange::Multiplies { tapped, by }
                if tapped_controller == effect.controller
                    && tapped.matches(s, t, slot, effect.controller, &words) =>
            {
                multiplier = multiplier.checked_mul(by)?;
            }
            ManaChange::ReplaceIfAtLeast {
                tapped,
                min_amount,
                replacement,
            } if is_land && tapped.matches(s, t, slot, effect.controller, &words) => {
                replacements.push((min_amount, replacement));
            }
            ManaChange::Adds { .. }
            | ManaChange::Multiplies { .. }
            | ManaChange::ReplaceIfAtLeast { .. } => {}
        }
    }
    for &source_slot in s.battlefield() {
        let source_controller = s.controller(source_slot);
        for (_, a) in s.abilities(t, source_slot) {
            let Some(change) = a.changes_mana() else {
                continue;
            };
            match *change {
                ManaChange::Adds { tapped, added } => {
                    let matches = match tapped {
                        Tapped::A(filter) => {
                            let words = s.words_of(source_slot);
                            filter.matches(s, t, slot, source_controller, &words)
                        }
                        Tapped::Your(filter) => {
                            tapped_controller == source_controller && {
                                let words = s.words_of(source_slot);
                                filter.matches(s, t, slot, source_controller, &words)
                            }
                        }
                        Tapped::AttachedTo => s.object(source_slot).attached_to() == Some(slot),
                    };
                    if matches {
                        record(added)?;
                    }
                }
                ManaChange::ReplaceIfAtLeast {
                    tapped,
                    min_amount,
                    replacement,
                } => {
                    let words = s.words_of(source_slot);
                    if is_land && tapped.matches(s, t, slot, source_controller, &words) {
                        replacements.push((min_amount, replacement));
                    }
                }
                ManaChange::Multiplies { tapped, by } => {
                    let words = s.words_of(source_slot);
                    if tapped_controller == source_controller
                        && tapped.matches(s, t, slot, source_controller, &words)
                    {
                        multiplier = multiplier.checked_mul(by)?;
                    }
                }
            }
        }
    }
    Some((terms, type_produced, multiplier, replacements))
}

/// Reads an activation with only a tap or self-sacrifice cost.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn activation_on<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    a: &crate::card::Ability,
    extra_terms: &[(u8, u8, bool)],
    type_produced: u8,
    multiplier: u8,
    replacements: &[(u8, ManaSet)],
    words: Words,
) -> Option<Activation> {
    let tapped = a.cost().does(CostAction::Tap);
    let payable = (tapped || a.cost().mana.is_zero())
        && !a.cost().parts().is_empty()
        && a.cost().parts().iter().all(|part| {
            matches!(
                part,
                CostPart::This(CostAction::Tap | CostAction::Sacrifice)
            )
        });
    if !payable {
        return None;
    }
    let (extra_terms, type_produced, multiplier) = if tapped {
        (extra_terms, type_produced, multiplier)
    } else {
        (&[][..], 0, 1)
    };
    let mut own_terms = Vec::new();
    let mut base_amount = 0u64;
    for term in a.product() {
        let n = if let Amount::Fixed(n) = term.amount {
            n
        } else {
            crate::interpret::amount_through(s, t, slot, term.amount, Some(words)).ok()?
        };
        if n == 0 {
            continue;
        }
        let kinds = match term.kinds {
            beryl_card::Kinds::Fixed(bits) => bits,
            beryl_card::Kinds::CouldProduce(filter) => {
                reference_could_produce(s, t, s.controller(slot), filter, &words)
            }
            beryl_card::Kinds::ColorsOfExiledWithThis => reference_exiled_colors(s, t, slot),
        };
        if kinds == 0 {
            continue;
        }
        base_amount += u64::from(n);
        if multiplier > 1 && !term.uniform && !kinds.is_power_of_two() && n > 1 {
            for _ in 0..n {
                own_terms.push((kinds, multiplier, true));
            }
        } else {
            let scaled = n.checked_mul(multiplier)?;
            let uniform = term.uniform || (multiplier > 1 && !kinds.is_power_of_two());
            own_terms.push((kinds, scaled, uniform));
        }
    }
    if tapped
        && let Some((_, mana)) = replacements
            .iter()
            .find(|(min, _)| base_amount >= u64::from(*min))
    {
        own_terms.clear();
        own_terms.push((mana.colors, mana.amount, false));
    }
    let mut price = a.cost().mana;
    if super::reference_spends_as_any_color(s, t, s.controller(slot), slot) {
        price = price.as_any_color();
    }
    // A mana ability that produces nothing triggers no additions (see CR 106.12a).
    if own_terms.is_empty() {
        return Some(Activation::of(price, &[]));
    }
    let restricted = a.spend().is_some();
    if type_produced == 0 {
        return Some(Activation::of_split(
            price,
            &own_terms,
            extra_terms,
            restricted,
        ));
    }
    // Expand the product to concrete colors before adding triggered mana.
    let mut makes: Vec<Vec<u8>> = vec![Vec::new()];
    for &(kinds, amount, uniform) in &own_terms {
        let single_kinds: Vec<u8> = (0..6)
            .map(|k| 1u8 << k)
            .filter(|k| kinds & k != 0)
            .collect();
        if uniform || amount == 1 || single_kinds.len() == 1 {
            makes = makes
                .iter()
                .flat_map(|made| {
                    single_kinds.iter().map(move |&kind| {
                        let mut more = made.clone();
                        more.extend(std::iter::repeat_n(kind, usize::from(amount)));
                        more
                    })
                })
                .collect();
        } else {
            for _ in 0..amount {
                makes = makes
                    .iter()
                    .flat_map(|made| {
                        single_kinds.iter().map(move |&kind| {
                            let mut more = made.clone();
                            more.push(kind);
                            more
                        })
                    })
                    .collect();
            }
        }
    }
    let mut result_makes = Vec::with_capacity(makes.len());
    for made in makes {
        let produced_mask = made.iter().copied().fold(0u8, |acc, k| acc | k);
        let (mut unres, res) = if restricted {
            (Vec::new(), made)
        } else {
            (made, Vec::new())
        };
        for &(kinds, amount, _) in extra_terms {
            unres.extend(std::iter::repeat_n(kinds, usize::from(amount)));
        }
        unres.extend(std::iter::repeat_n(
            produced_mask,
            usize::from(type_produced),
        ));
        let pair = (unres, res);
        if !result_makes.contains(&pair) {
            result_makes.push(pair);
        }
    }
    Some(Activation {
        price,
        makes: result_makes,
    })
}

#[cfg(test)]
fn activation(a: &crate::card::Ability) -> Option<Activation> {
    let tap_only = a.cost().does(CostAction::Tap)
        && a.cost().parts().iter().all(|part| {
            matches!(
                part,
                CostPart::This(CostAction::Tap | CostAction::Sacrifice)
            )
        });
    if !tap_only {
        return None;
    }
    let mut terms = Vec::new();
    for term in a.product() {
        let (beryl_card::Kinds::Fixed(bits), Amount::Fixed(n)) = (term.kinds, term.amount) else {
            return None;
        };
        terms.push((bits, n, term.uniform));
    }
    Some(Activation::of(a.cost().mana, &terms))
}

/// Whether `cost` can be paid from the units of `pool` and those that the permanents'
/// activations make, each permanent tapped for at most one of its activations, in an order in
/// which each activation's price is paid from the units then in the pool: every order and every
/// way of paying each price, tried. `None` as [`reference_sequences`] says.
#[cfg(test)]
fn sequences_pay(pool: &[u8], permanents: &[Vec<Activation>], cost: ManaCost) -> Option<bool> {
    sequences_pay_with(pool, permanents, cost, &[])
}

/// [`sequences_pay`] with the units of `spare` beside, which pay the cost and never a price.
fn sequences_pay_with(
    pool: &[u8],
    permanents: &[Vec<Activation>],
    cost: ManaCost,
    spare: &[u8],
) -> Option<bool> {
    let priced = permanents
        .iter()
        .flatten()
        .filter(|a| a.is_priced())
        .count();
    if priced > MOST_PRICED {
        SKIPPED.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    // A permanent with no priced activation is tapped first, for one of them: more mana never
    // makes a cost unpayable, and what it makes may pay a price. Where each of its
    // activations makes one unit, that is one unit of any of their kinds. Each start is kept
    // once, sorted: under Mana Flare each land of two colors makes two units of either, and
    // a list of every order would double with each such land.
    let (flexible, plain): (Vec<_>, Vec<_>) = permanents
        .iter()
        .partition(|options| options.iter().any(Activation::is_priced));
    // Every start holds the pool, the spare units and at least the fewest units each plain
    // permanent makes. Past `UNITS`, `search` answers `None` from every start, so answer it
    // here, before the starts are listed: with a hundred lands of two ways each, the list
    // would take minutes to build and none of it would be searched.
    let fewest: usize = plain
        .iter()
        .map(|options| {
            options
                .iter()
                .flat_map(|a| &a.makes)
                .map(|(u, r)| u.len() + r.len())
                .min()
                .unwrap_or(0)
        })
        .sum();
    if pool.len() + spare.len() + fewest > UNITS {
        return None;
    }
    let mut init_spare = spare.to_vec();
    init_spare.sort_unstable();
    let mut starts: BTreeSet<(Vec<u8>, Vec<u8>)> = BTreeSet::from([(pool.to_vec(), init_spare)]);
    for options in plain {
        let makes: Vec<&(Vec<u8>, Vec<u8>)> = options.iter().flat_map(|a| &a.makes).collect();
        let one_unres = makes.iter().all(|(u, r)| u.len() == 1 && r.is_empty());
        let ways: Vec<(Vec<u8>, Vec<u8>)> = if one_unres {
            vec![(
                vec![makes.iter().fold(0, |kinds, (u, _)| kinds | u[0])],
                Vec::new(),
            )]
        } else {
            makes.into_iter().cloned().collect()
        };
        starts = starts
            .iter()
            .flat_map(|(start_u, start_r)| {
                ways.iter().map(move |(made_u, made_r)| {
                    let (mut u, mut r) = (start_u.clone(), start_r.clone());
                    u.extend(made_u);
                    u.sort_unstable();
                    r.extend(made_r);
                    r.sort_unstable();
                    (u, r)
                })
            })
            .collect();
    }
    let flexible: Vec<&Vec<Activation>> = flexible.into_iter().collect();
    let mut seen = BTreeSet::new();
    let mut unknown = false;
    for (start_u, start_r) in starts {
        match search(start_u, 0, &flexible, cost, &start_r, &mut seen) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => unknown = true,
        }
    }
    (!unknown).then_some(false)
}

/// [`sequences_pay`] from `pool` once the permanents in `used`, a bit per place in `flexible`,
/// were tapped: whether the cost is paid now, with the units of `spare` beside, or after
/// tapping one more. `seen` holds the positions already tried.
fn search(
    mut pool: Vec<u8>,
    used: u16,
    flexible: &[&Vec<Activation>],
    cost: ManaCost,
    spare: &[u8],
    seen: &mut BTreeSet<(u16, Vec<u8>, Vec<u8>)>,
) -> Option<bool> {
    if pool.len() + spare.len() > UNITS {
        return None;
    }
    let paid = if spare.is_empty() {
        reference_pays(&pool, cost)
    } else {
        reference_pays(&[pool.as_slice(), spare].concat(), cost)
    };
    if paid {
        return Some(true);
    }
    pool.sort_unstable();
    let mut sorted_spare = spare.to_vec();
    sorted_spare.sort_unstable();
    if !seen.insert((used, pool.clone(), sorted_spare)) {
        return Some(false);
    }
    let mut unknown = false;
    for (i, options) in flexible.iter().enumerate() {
        if used & (1 << i) != 0 {
            continue;
        }
        for activation in *options {
            for left in payments(&pool, activation.price) {
                for (made_u, made_r) in &activation.makes {
                    let mut next = left.clone();
                    next.extend(made_u);
                    let mut next_spare = spare.to_vec();
                    next_spare.extend(made_r);
                    match search(next, used | (1 << i), flexible, cost, &next_spare, seen) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => unknown = true,
                    }
                }
            }
        }
    }
    (!unknown).then_some(false)
}

/// What is left of `pool`, a sorted list of units, after each way of paying `price` from it:
/// every choice of as many units as the price takes that pays it, each choice of how many units
/// of each set of kinds once.
pub(super) fn payments(pool: &[u8], price: ManaCost) -> Vec<Vec<u8>> {
    let total = usize::try_from(price.total(0)).expect("a price fits a usize");
    if total == 0 {
        return vec![pool.to_vec()];
    }
    let mut kinds: Vec<(u8, usize)> = Vec::new();
    for &unit in pool {
        match kinds.last_mut() {
            Some((last, n)) if *last == unit => *n += 1,
            _ => kinds.push((unit, 1)),
        }
    }
    let mut out = Vec::new();
    let mut counts = vec![0; kinds.len()];
    choose(&kinds, 0, total, &mut counts, &mut |counts| {
        let spent: Vec<u8> = (kinds.iter().zip(counts))
            .flat_map(|(&(unit, _), &n)| std::iter::repeat_n(unit, n))
            .collect();
        if reference_pays(&spent, price) {
            let left = (kinds.iter().zip(counts))
                .flat_map(|(&(unit, have), &n)| std::iter::repeat_n(unit, have - n))
                .collect();
            out.push(left);
        }
    });
    out
}

/// Calls `each` with every way of taking `left` units from the sets of kinds of `kinds` from
/// the one at `at` on, as a count for each set.
fn choose(
    kinds: &[(u8, usize)],
    at: usize,
    left: usize,
    counts: &mut Vec<usize>,
    each: &mut dyn FnMut(&[usize]),
) {
    if at == kinds.len() {
        if left == 0 {
            each(counts);
        }
        return;
    }
    for n in 0..=left.min(kinds[at].1) {
        counts[at] = n;
        choose(kinds, at + 1, left - n, counts, each);
    }
    counts[at] = 0;
}

#[cfg(test)]
mod tests {
    use super::{Activation, activation, sequences_pay};
    use crate::card::{Ability, Cost, CostPart, ManaColor, ManaCost, ManaSet, mana};
    use beryl_card::Term;

    const W: u8 = 1;
    const U: u8 = 2;

    /// "{1}, {T}: Add {C}{C}.", whose product is two terms.
    static STONE: Ability = Ability::mana_of(
        Cost::of(mana("{1}"), &[CostPart::TAP]),
        &[
            Term::one(ManaColor::Colorless),
            Term::one(ManaColor::Colorless),
        ],
    );
    static PLAINS: Ability = Ability::tap_for_mana(ManaSet::one(ManaColor::White));

    /// "{1}, {T}: Add {C}{C}.", as two terms of one mana.
    fn mind_stone_like() -> Vec<Activation> {
        vec![activation(&STONE).expect("read")]
    }

    fn plains() -> Vec<Activation> {
        vec![activation(&PLAINS).expect("read")]
    }

    /// A source that costs {1} to make two mana cannot pay for itself: its own mana is made
    /// after its price is paid.
    #[test]
    fn a_priced_source_cannot_pay_its_own_price() {
        let alone = [mind_stone_like()];
        assert_eq!(
            sequences_pay(&[], &alone, ManaCost::generic(1)),
            Some(false)
        );
        assert_eq!(
            sequences_pay(&[], &alone, ManaCost::generic(2)),
            Some(false)
        );
        // One floating mana pays its price: two mana, never three.
        assert_eq!(
            sequences_pay(&[U], &alone, ManaCost::generic(2)),
            Some(true)
        );
        assert_eq!(
            sequences_pay(&[U], &alone, ManaCost::generic(3)),
            Some(false)
        );
    }

    /// Two of them and one land make three: the land pays the first price, and one of its two
    /// mana pays the second's.
    #[test]
    fn two_priced_sources_and_a_land_make_three() {
        let board = [mind_stone_like(), mind_stone_like(), plains()];
        assert_eq!(sequences_pay(&[], &board, ManaCost::generic(3)), Some(true));
        assert_eq!(
            sequences_pay(&[], &board, ManaCost::generic(4)),
            Some(false)
        );
        // The Plains' {W} pays a price or the cost, never both: no {W} is left once the
        // stones are tapped, and without them it is the only mana.
        assert_eq!(sequences_pay(&[], &board, mana("{W}")), Some(true));
        assert_eq!(sequences_pay(&[], &board, mana("{1}{W}")), Some(false));
        assert_eq!(sequences_pay(&[], &board, mana("{C}{C}{C}")), Some(true));
    }

    /// Units of a term chosen apart may each be any of its kinds; a term of one kind for all
    /// its units makes all of them that kind.
    #[test]
    fn a_term_chooses_its_kinds_as_it_says() {
        let apart = [vec![Activation::of(ManaCost::NONE, &[(W | U, 2, false)])]];
        assert_eq!(sequences_pay(&[], &apart, mana("{W}{U}")), Some(true));
        let together = [vec![Activation::of(ManaCost::NONE, &[(W | U, 2, true)])]];
        assert_eq!(sequences_pay(&[], &together, mana("{W}{U}")), Some(false));
        assert_eq!(sequences_pay(&[], &together, mana("{U}{U}")), Some(true));
    }
}
