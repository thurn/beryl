//! Evaluated terms and concrete outcome enumeration for `mana::rich`.
//!
//! Implements: none. Enumerates mana assignments for rich mana abilities.

use vellum_card::CounterKind;
use vellum_kernel::{Number, UnsignedNumber};

use crate::bitboard::Bitboard;
use crate::card::{Ability, AbilityKind, Amount, CostAction, ManaCost, ObjectAbility, Timing};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::objects::linked::exiled_colors;
use crate::state::{Derived, State};
use crate::table::{
    Capability, FaceFacts, GameTable, is_sacrificed, is_tap_for_mana, is_tap_with_mana_price,
    removed_counter,
};

use super::super::changes::{self, MatchingChanges, Product};
use super::super::remembered::{self, Paying};
use super::super::sources::{allowed, can_tap};
use super::super::{CLASSES, KINDS};
use super::{Extra, RichSupply};

/// One evaluated term of a mana ability's product: `amount` units of mana of `kinds`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(in crate::mana) struct EvaluatedTerm<M> {
    pub(in crate::mana) kinds: u8,
    pub(in crate::mana) amount: M,
    pub(in crate::mana) uniform: bool,
}

/// One mana ability on an [`super::Extra`] permanent, with its terms evaluated for the board now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::struct_excessive_bools)] // Each is one independent fact about the activation.
pub(in crate::mana) struct RichActivation<M> {
    /// `None` for the intrinsic mana ability of a basic land type (see CR 305.6).
    pub(super) ability: Option<ObjectAbility>,
    /// The original kind of an intrinsic ability, even when its output changes.
    pub(super) intrinsic: u8,
    /// The original amount and the selected result when threshold replacements are live.
    pub(super) replacement: Option<(u64, Product)>,
    pub(super) price: ManaCost,
    pub(super) terms: [EvaluatedTerm<M>; 8],
    /// Leading terms produced by the tapped ability itself (`terms[..own_term_count]`);
    /// fixed additions from [`vellum_card::Added::Of`] follow in `terms[own_term_count..term_count]`.
    pub(super) own_term_count: u8,
    pub(super) term_count: u8,
    /// Count of [`vellum_card::Added::TypeProduced`] triggers matching this tap.
    pub(super) type_produced: M,
    pub(in crate::mana) consumed: bool,
    /// Whether the ability's own mana is restricted (see CR 106.6): its `own_terms` pay only
    /// the cost, while `extra_terms` and `type_produced` from mana-changing triggers are
    /// unrestricted.
    pub(super) restricted: bool,
    /// Whether the ability's restriction attaches a rider to the spell it pays for.
    pub(super) rider: bool,
    /// Whether the ability has a condition ("Activate only if ..."), read as the board stood
    /// before the payment, so the payment activates it before it sacrifices anything.
    pub(super) conditional: bool,
    /// Whether the ability can be activated only once (exhaust), so a payment spends it only
    /// where no other plan pays ([`super::spends_limited`]).
    pub(super) limited: bool,
    /// The kind of counter its cost removes from its source ([`removed_counter`]).
    pub(super) removes: Option<CounterKind>,
}

impl<M: UnsignedNumber> RichActivation<M> {
    pub(super) fn terms(&self) -> &[EvaluatedTerm<M>] {
        &self.terms[..usize::from(self.term_count)]
    }

    fn own_terms(&self) -> &[EvaluatedTerm<M>] {
        &self.terms[..usize::from(self.own_term_count)]
    }

    fn extra_terms(&self) -> &[EvaluatedTerm<M>] {
        &self.terms[usize::from(self.own_term_count)..usize::from(self.term_count)]
    }

    pub(in crate::mana) fn total_mana(&self) -> u64 {
        self.terms()
            .iter()
            .fold(0u64, |acc, t| acc.saturating_add(t.amount.to_u64()))
            .saturating_add(self.type_produced.to_u64())
    }

    /// Calls `f` with each concrete color assignment this activation can produce. A false
    /// result stops enumeration, while an assignment that exceeds the layout returns `Full`.
    fn each_made(
        &self,
        f: &mut impl FnMut([M; KINDS]) -> Result<bool, Full>,
    ) -> Result<bool, Full> {
        let mut made = [M::ZERO; KINDS];
        if self.type_produced.is_zero() {
            return assign_terms(self.terms(), 0, &mut made, f);
        }
        assign_terms(self.own_terms(), 0, &mut made, &mut |own| {
            self.each_added(own, own, f)
        })
    }

    /// Calls `f` with each (unrestricted, restricted) concrete color assignment. The ability's
    /// own terms are restricted when `self.restricted`; triggered mana is unrestricted.
    pub(super) fn each_made_split(
        &self,
        f: &mut impl FnMut([M; KINDS], [M; KINDS]) -> Result<bool, Full>,
    ) -> Result<bool, Full> {
        if !self.restricted {
            return self.each_made(&mut |made| f(made, [M::ZERO; KINDS]));
        }
        let mut made = [M::ZERO; KINDS];
        assign_terms(self.own_terms(), 0, &mut made, &mut |own| {
            self.each_added(own, [M::ZERO; KINDS], &mut |added| f(added, own))
        })
    }

    /// Adds fixed bonus mana and then assigns each bonus unit of a type the ability produced.
    fn each_added(
        &self,
        own: [M; KINDS],
        mut made: [M; KINDS],
        f: &mut impl FnMut([M; KINDS]) -> Result<bool, Full>,
    ) -> Result<bool, Full> {
        for term in self.extra_terms() {
            let k = term.kinds.trailing_zeros() as usize;
            made[k] = made[k].checked_add(term.amount).ok_or(Full::here())?;
        }
        let mut produced = 0;
        for (k, n) in own.into_iter().enumerate() {
            if !n.is_zero() {
                produced |= 1 << k;
            }
        }
        if produced == 0 {
            return f(made);
        }
        assign_each_of(produced, 0, self.type_produced, &mut made, &mut |m| f(*m))
    }

    /// Calls `f` with each (unrestricted, restricted) pair of mana supplies. An unrestricted
    /// ability without a type-produced trigger needs concrete colors only for uniform terms.
    pub(super) fn each_units_split(
        &self,
        base: &RichSupply,
        restricted: &RichSupply,
        f: &mut impl FnMut(RichSupply, RichSupply) -> Result<bool, Full>,
    ) -> Result<bool, Full> {
        if !self.restricted && self.type_produced.is_zero() {
            // Assigning every term that can make a kind to that kind gives its maximum.
            let mut most = [M::ZERO; KINDS];
            for term in self.terms() {
                for (k, n) in most.iter_mut().enumerate() {
                    if term.kinds & (1 << k) != 0 {
                        *n = n.checked_add(term.amount).ok_or(Full::here())?;
                    }
                }
            }
            return assign_term_units(self.terms(), 0, *base, &mut |u| f(u, *restricted));
        }
        self.each_made_split(&mut |unres, res| {
            let mut u = *base;
            let mut r = *restricted;
            for (k, (nu, nr)) in unres.into_iter().zip(res).enumerate() {
                if !nu.is_zero() {
                    u.add(1 << k, nu.to_i64());
                }
                if !nr.is_zero() {
                    r.add(1 << k, nr.to_i64());
                }
            }
            f(u, r)
        })
    }
}

/// A concrete outcome of activating one member of an extra class.
#[derive(Clone, Copy, Debug)]
pub(super) struct Outcome<M> {
    pub(super) activation: usize,
    pub(super) unrestricted: [M; KINDS],
    pub(super) restricted: [M; KINDS],
}

impl<L: Layout> Extra<L> {
    /// Enumerates the products for a plan, reusing the outcomes if a payability check kept them.
    pub(super) fn each_outcome(&self, mut f: impl FnMut(Outcome<L::Mana>)) -> Result<(), Full> {
        if let Some(cached) = self.outcomes.get() {
            let cached = cached.as_ref().map_err(|&err| err)?;
            for &outcome in cached {
                f(outcome);
            }
            return Ok(());
        }
        for (activation, act) in self.activations.iter().enumerate() {
            act.each_made_split(&mut |unrestricted, restricted| {
                f(Outcome {
                    activation,
                    unrestricted,
                    restricted,
                });
                Ok(true)
            })?;
        }
        Ok(())
    }

    /// Keeps the concrete outcomes for repeated two-kind payability queries.
    pub(super) fn outcomes(&self) -> Result<&[Outcome<L::Mana>], Full> {
        self.outcomes
            .get_or_init(|| {
                let mut outcomes = Vec::new();
                self.each_outcome(|outcome| outcomes.push(outcome))?;
                Ok(outcomes)
            })
            .as_deref()
            .map_err(|&err| err)
    }
}

/// Collects the rich activations of a permanent the plain source scan could not represent.
/// Reuses the activation buffer when another source in its class already owns the same list.
/// Returns whether any activation makes restricted mana.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(in crate::mana) fn collect_extra<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    d: &Derived<L>,
    paying: Paying<L>,
    changes: Option<Result<MatchingChanges<L::Slot>, Full>>,
    extras: &mut Vec<Extra<L>>,
    activations: &mut Vec<RichActivation<L::Mana>>,
) -> Result<bool, Full> {
    let can_tap = can_tap(s, player, slot, d);
    if !can_tap && (d.controller != player || !t.can(Capability::SacrificeAlternative)) {
        return Ok(false);
    }
    let changes = match changes {
        _ if !can_tap => MatchingChanges::default(),
        Some(changes) => changes?,
        None if s.has_mana_changes() => changes::matching(s, t, slot)?,
        None => MatchingChanges::default(),
    };
    activations.clear();
    let intrinsic = if can_tap {
        s.intrinsic_mana(t, slot)
    } else {
        0
    };
    let intrinsic_products = if intrinsic != 0 && changes.can_replace() {
        changes.products(1)
    } else {
        Vec::new()
    };
    let plain_product = Product {
        mana: None,
        multiplier: changes.multiplier,
    };
    for k in (0..KINDS).filter(|k| intrinsic & (1 << k) != 0) {
        let act = RichActivation {
            ability: None,
            intrinsic: 1 << k,
            replacement: None,
            price: ManaCost::NONE,
            terms: [EvaluatedTerm::default(); 8],
            own_term_count: 0,
            term_count: 0,
            type_produced: L::Mana::ZERO,
            consumed: false,
            restricted: false,
            rider: false,
            conditional: false,
            limited: false,
            removes: None,
        };
        if changes.can_replace() {
            for &product in &intrinsic_products {
                record_activation(
                    act,
                    &[(1 << k, 1, false)],
                    &changes,
                    Some(1),
                    product,
                    activations,
                )?;
            }
        } else {
            record_activation(
                act,
                &[(1 << k, 1, false)],
                &changes,
                None,
                plain_product,
                activations,
            )?;
        }
    }
    let reads_restrictions = paying.reads_restrictions(t);
    let mut has_restricted = false;
    // A tapped permanent activates only a mana ability without {T}, which few faces have.
    let abilities = if can_tap {
        s.abilities(t, slot)
    } else {
        super::super::sources::abilities_if(s, t, slot, FaceFacts::has_mana_beyond_tap)
    };
    for (obj_ability, a) in abilities {
        if a.kind() != AbilityKind::Mana
            || (!can_tap && a.cost().does(CostAction::Tap))
            || a.timing() == Timing::AsInstant
            || !allowed(s, t, slot, a, player, || s.ability_words(slot, obj_ability))
            || super::super::limits::used_up(s, slot, obj_ability, a)
        {
            continue;
        }
        let (restricted, rider) = if let Some(restriction) = a.spend() {
            if !reads_restrictions {
                continue;
            }
            let Some(id) = t.restriction_id(restriction) else {
                continue;
            };
            if !paying.accepts(t, id, remembered::chosen_type(s, slot)) {
                continue;
            }
            (true, restriction.rider.is_some())
        } else {
            (false, false)
        };
        // A cost that removes a counter can be paid only while the source has one (see
        // CR 118.3). Without {T}, it can be paid once for each counter, so the ability is an
        // extra of its own that the payment may activate that many times.
        let counters = removed_counter(a).map(|kind| s.counters_of(slot, kind).to_u64());
        if counters == Some(0) {
            continue;
        }
        if let Some(n) = counters.filter(|_| !a.cost().does(CostAction::Tap)) {
            let mut own = Vec::new();
            eval_activation(
                s,
                t,
                slot,
                obj_ability,
                a,
                &changes,
                restricted,
                rider,
                &mut own,
            )?;
            if !own.is_empty() {
                has_restricted |= restricted;
                push_repeated(s, slot, u8::try_from(n).unwrap_or(u8::MAX), own, extras)?;
            }
            continue;
        }
        let before = activations.len();
        eval_activation(
            s,
            t,
            slot,
            obj_ability,
            a,
            &changes,
            restricted,
            rider,
            activations,
        )?;
        has_restricted |= restricted && activations.len() != before;
    }
    if activations.is_empty() {
        return Ok(has_restricted);
    }
    let key = s.definition(slot).key();
    // Permanents of one card with the same activations are one extra, though an effect such as
    // Mana Flare or Urborg, Tomb of Yawgmoth changes what they make: the activations above
    // apply it, and each names the ability it activates, so one that lost or gained a mana
    // ability has different activations. A player may control more such lands than there is
    // room for extras.
    // A stack of identical tokens is one slot that stands for several permanents, each with
    // the abilities (see CR 111.4 on tokens): each counts, as a payment taps or sacrifices them
    // one at a time. A plan counts an extra's activations in a byte, so a stack of more than
    // 255 counts as 255, which never says it pays what it cannot.
    let copies = u8::try_from(s.multiplicity(slot)).unwrap_or(u8::MAX);
    if let Some(existing) = extras.iter_mut().find(|e| {
        !e.repeats
            && e.least == key
            && e.count.checked_add(copies).is_some()
            && e.activations == *activations
    }) {
        existing.members.insert(slot);
        existing.count += copies;
        return Ok(has_restricted);
    }
    if extras.len() >= CLASSES {
        return Err(Full::here());
    }
    let most = activations
        .iter()
        .map(RichActivation::total_mana)
        .max()
        .unwrap_or(0);
    extras.push(Extra {
        members: Bitboard::single(slot),
        count: copies,
        most,
        free: std::cell::OnceCell::new(),
        outcomes: std::cell::OnceCell::new(),
        least: key,
        activations: std::mem::take(activations),
        repeats: false,
    });
    Ok(has_restricted)
}

/// Adds an extra of the one permanent in `slot` whose `activations` it may make `count` times:
/// a mana ability without {T} whose cost removes a counter from the permanent, once for each
/// counter. It is never merged with another permanent's, whose counters differ.
fn push_repeated<L: Layout>(
    s: &State<L>,
    slot: L::Slot,
    count: u8,
    activations: Vec<RichActivation<L::Mana>>,
    extras: &mut Vec<Extra<L>>,
) -> Result<(), Full> {
    if extras.len() >= CLASSES {
        return Err(Full::here());
    }
    let most = activations
        .iter()
        .map(RichActivation::total_mana)
        .max()
        .unwrap_or(0);
    extras.push(Extra {
        members: Bitboard::single(slot),
        count,
        most,
        free: std::cell::OnceCell::new(),
        outcomes: std::cell::OnceCell::new(),
        least: s.definition(slot).key(),
        activations,
        repeats: true,
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn eval_activation<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    obj_ability: ObjectAbility,
    a: &Ability,
    changes: &MatchingChanges<L::Slot>,
    restricted: bool,
    rider: bool,
    activations: &mut Vec<RichActivation<L::Mana>>,
) -> Result<(), Full> {
    if !is_sacrificed(a)
        && !is_tap_for_mana(a)
        && !is_tap_with_mana_price(a)
        && removed_counter(a).is_none()
    {
        return Ok(());
    }
    let mut terms = [(0, 0, false); 8];
    let mut count = 0;
    let words = || s.ability_words(slot, obj_ability);
    for term in a.product() {
        let amount = if let Amount::Fixed(n) = term.amount {
            u64::from(n)
        } else {
            crate::interpret::counted_amount_through(s, t, slot, term.amount, words())?.to_u64()
        };
        if amount == 0 {
            continue;
        }
        let kinds = match term.kinds {
            vellum_card::Kinds::Fixed(bits) => bits,
            vellum_card::Kinds::CouldProduce(filter) => {
                changes::could_produce(s, t, s.controller(slot), filter, &words())
            }
            vellum_card::Kinds::ColorsOfExiledWithThis => exiled_colors(s, t, s.object_ref(slot)),
            vellum_card::Kinds::CommanderIdentity => t.commander_identity(s.controller(slot)),
        };
        if kinds != 0 {
            *terms.get_mut(count).ok_or(Full::here())? = (kinds, amount, term.uniform);
            count += 1;
        }
    }
    // An activation that makes no mana contributes no triggered additions (see CR 106.12a).
    if count == 0 {
        return Ok(());
    }
    let mut price =
        crate::continuous::ability_cost::reduced_mana(s, t, s.controller(slot), slot, a);
    if crate::continuous::rule_change::spends_as_any_color(s, t, s.controller(slot), slot) {
        price = price.as_any_color();
    }
    let act = RichActivation {
        ability: Some(obj_ability),
        intrinsic: 0,
        replacement: None,
        price,
        terms: [EvaluatedTerm::default(); 8],
        own_term_count: 0,
        term_count: 0,
        type_produced: L::Mana::ZERO,
        consumed: a.cost().does(CostAction::Sacrifice),
        restricted,
        rider,
        conditional: a.condition().is_some(),
        limited: a.limit() != crate::card::Limit::None,
        removes: removed_counter(a),
    };
    let no_changes = MatchingChanges::default();
    let changes = if a.cost().does(CostAction::Tap) {
        changes
    } else {
        &no_changes
    };
    let terms = &terms[..count];
    if changes.can_replace() {
        let base = terms
            .iter()
            .fold(0u64, |total, &(_, n, _)| total.saturating_add(n));
        for product in changes.products(base) {
            record_activation(act, terms, changes, Some(base), product, activations)?;
        }
        Ok(())
    } else {
        let product = Product {
            mana: None,
            multiplier: changes.multiplier,
        };
        record_activation(act, terms, changes, None, product, activations)
    }
}

/// Records one replacement outcome as an alternative activation of the same permanent.
fn record_activation<M: UnsignedNumber, S>(
    mut act: RichActivation<M>,
    terms: &[(u8, u64, bool)],
    changes: &MatchingChanges<S>,
    base: Option<u64>,
    product: Product,
    activations: &mut Vec<RichActivation<M>>,
) -> Result<(), Full> {
    let replacement = product
        .mana
        .map(|mana| [(mana.colors, u64::from(mana.amount), false)]);
    let terms = replacement.as_ref().map_or(terms, |term| &term[..]);
    let multiplier = product.multiplier;
    let mut count = 0;
    for &(kinds, amount, uniform) in terms {
        let copies = if multiplier > 1 && !uniform && !kinds.is_power_of_two() {
            amount
        } else {
            1
        };
        let scaled = (amount / copies)
            .checked_mul(multiplier)
            .ok_or(Full::here())?;
        let term = EvaluatedTerm {
            kinds,
            amount: M::try_from_u64(scaled).ok_or(Full::here())?,
            uniform: uniform || (multiplier > 1 && !kinds.is_power_of_two()),
        };
        for _ in 0..copies {
            *act.terms.get_mut(count).ok_or(Full::here())? = term;
            count += 1;
        }
    }
    act.own_term_count = u8::try_from(count).expect("fits u8");
    changes::append_extra_mana(&mut act.terms, count, &mut count, changes.fixed)?;
    act.term_count = u8::try_from(count).expect("fits u8");
    act.type_produced = M::try_from_u64(changes.type_produced).ok_or(Full::here())?;
    act.replacement = base.map(|base| (base, product));
    activations.push(act);
    Ok(())
}

fn assign_terms<M: UnsignedNumber>(
    terms: &[EvaluatedTerm<M>],
    ix: usize,
    made: &mut [M; KINDS],
    f: &mut impl FnMut([M; KINDS]) -> Result<bool, Full>,
) -> Result<bool, Full> {
    let Some(&term) = terms.get(ix) else {
        return f(*made);
    };
    if term.kinds.is_power_of_two() {
        let k = term.kinds.trailing_zeros() as usize;
        made[k] = made[k].checked_add(term.amount).ok_or(Full::here())?;
        let cont = assign_terms(terms, ix + 1, made, f);
        made[k] -= term.amount;
        return cont;
    }
    if term.uniform {
        for k in 0..KINDS {
            if term.kinds & (1 << k) != 0 {
                made[k] = made[k].checked_add(term.amount).ok_or(Full::here())?;
                let cont = assign_terms(terms, ix + 1, made, f);
                made[k] -= term.amount;
                if !cont? {
                    return Ok(false);
                }
            }
        }
        return Ok(true);
    }
    assign_each_of(term.kinds, 0, term.amount, made, &mut |m| {
        assign_terms(terms, ix + 1, m, f)
    })
}

fn assign_each_of<M: UnsignedNumber>(
    kinds: u8,
    from: usize,
    left: M,
    made: &mut [M; KINDS],
    f: &mut impl FnMut(&mut [M; KINDS]) -> Result<bool, Full>,
) -> Result<bool, Full> {
    if left.is_zero() {
        return f(made);
    }
    for k in from..KINDS {
        if kinds & (1 << k) == 0 {
            continue;
        }
        let rest_mask = kinds & !((1u8 << (k + 1)).wrapping_sub(1));
        let min_n = if rest_mask == 0 { left.to_u64() } else { 0 };
        for n in (min_n..=left.to_u64()).rev() {
            let n = M::try_from_u64(n).expect("bounded by the term");
            made[k] = made[k].checked_add(n).ok_or(Full::here())?;
            let cont = assign_each_of(kinds, k + 1, left - n, made, f);
            made[k] -= n;
            if !cont? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    Ok(true)
}

fn assign_term_units<M: UnsignedNumber>(
    terms: &[EvaluatedTerm<M>],
    ix: usize,
    mut units: RichSupply,
    f: &mut impl FnMut(RichSupply) -> Result<bool, Full>,
) -> Result<bool, Full> {
    let Some(&term) = terms.get(ix) else {
        return f(units);
    };
    // One mana of a kind chosen from several, as Talon Gates of Madara's "Add one mana of any
    // color", is one unit of those kinds: the payability checks that read these units choose
    // its kind when they spend it, as they do for a term whose mana may be of different kinds.
    // Only several mana that must all be one kind are tried a kind at a time.
    if !term.uniform || term.kinds.is_power_of_two() || term.amount <= M::ONE {
        units.add(term.kinds, term.amount.to_i64());
        return assign_term_units(terms, ix + 1, units, f);
    }
    for k in 0..KINDS {
        if term.kinds & (1 << k) != 0 {
            let mut next = units;
            next.add(1 << k, term.amount.to_i64());
            if !assign_term_units(terms, ix + 1, next, f)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
