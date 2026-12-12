//! What a spell or ability costs (CR 601.2f, CR 601.2h): its casting options, X and the total
//! cost.
//!
//! Implements: CR 107.3b, CR 118.6, CR 118.6a, CR 118.9a, CR 702.102c, CR 702.103a, CR 702.103d, CR 702.185a

use crate::bitboard::Bitboard;
use crate::card::{
    Ability, CastingOption, Castings, Chosen, CostAction, FACE_DOWN, Face, ManaCost, OptionKind,
    Words,
};
use crate::continuous::ability_cost;
use crate::continuous::rule_change;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::mana;
use crate::state::{CastStep, Casting, Pending, RuleKind, StackEntry, StackItem, State, Zone};
use crate::table::{Capability, GameTable};
use vellum_card::mana::{HybridCounts as _, SymbolCount};
use vellum_kernel::layout::PaymentCost;
use vellum_kernel::{Number as _, UnsignedNumber as _};

use super::activation_payment::ActivationPayment;
use super::convoke;
use super::legal::spent_by_cost;
use super::mana_payment::PermanentCost;
use super::steps::top;
use super::targets::source_of;

mod foretell;
mod only;
mod picks;
mod x_range;
pub(super) use foretell::foretold_sets;
pub(super) use only::only_sets;
pub(super) use picks::{graveyard_start, remember_cost_pick};
pub(super) use x_range::x_range_start;

/// Where a card is cast from, and what that changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum From {
    /// At priority, from a hand or under a permission.
    Priority,
    /// At priority, under a permission to cast the card without paying its mana cost, an
    /// alternative cost (see CR 118.9).
    PriorityFree,
    /// During a resolution that offers it (see CR 608.2g), for free or not. With `only`, the
    /// resolution is a triggered ability that offers the cast only for one alternative cost
    /// of the card, miracle's or madness's ([`only_sets`]).
    Resolution {
        free: bool,
        only: Option<OptionKind>,
    },
}

impl From {
    /// The same place, cast without paying the mana cost: how a cast that takes the free way
    /// a rule change gives ([`Castings::FREE`]) is priced.
    #[inline]
    pub(super) fn without_paying(self) -> From {
        match self {
            From::Priority | From::PriorityFree => From::PriorityFree,
            From::Resolution { only, .. } => From::Resolution { free: true, only },
        }
    }

    /// Whether the spell is cast without paying its mana cost.
    #[inline]
    pub(super) fn free(self) -> bool {
        matches!(
            self,
            From::PriorityFree | From::Resolution { free: true, .. }
        )
    }
}

/// The sets of a face's casting options that may be chosen together: any of the additional
/// costs, and at most one alternative cost
/// ([CR 118.9a](https://yawgatog.com/resources/magic-rules/#R1189a)): "Only one alternative
/// cost can be applied to any one spell as it's being cast." Casting without paying the mana
/// cost is itself an alternative cost, and so is a flashback cost, so `alternative` (one of
/// them is paid) excludes the face's own. A printed escape, flashback, retrace or disturb
/// cost is a way to cast the card from a graveyard (see CR 702.138a, see CR 702.81a), so only the
/// graveyard path (`GRAVEYARD`) requires and accepts one. Only a back face that lists its
/// front's disturb ([`Face::casts_disturbed`]) is cast for it (see [CR 702.146a]): "You may
/// cast this card transformed from your graveyard by paying [cost] rather than its mana
/// cost." The graveyard path accepts flashback only for a face that is an instant or sorcery
/// (see [CR 702.34a]): "You may cast this card from your graveyard if
/// the resulting spell is an instant or sorcery spell". The half of a split card with
/// aftermath is cast only from a graveyard, with its aftermath, and buyback is one of the
/// additional costs (see CR 702.127a, and see CR 702.27a).
///
/// [CR 702.34a]: https://yawgatog.com/resources/magic-rules/#R70234a
/// [CR 702.146a]: https://yawgatog.com/resources/magic-rules/#R702146a
///
/// A prototype card's printed face and its prototyped face list the same options. A cast of
/// the prototyped face chooses [`CastingOption::Prototype`] and a cast of the printed face
/// does not (see [CR 719.3]): "As a player casts a prototype card, the player chooses whether
/// they cast the card normally or cast it as a prototyped spell using the prototype keyword
/// ability".
///
/// [CR 719.3]: https://yawgatog.com/resources/magic-rules/#R7193
///
/// A card with bestow lists it on its printed face and on its bestowed face
/// ([`Face::bestowed`]) in the same way. A cast of the bestowed face chooses
/// [`CastingOption::Bestow`] and a cast of the printed face does not ([CR 702.103a]): "As you
/// cast this spell, you may choose to cast it bestowed. If you do, you pay [cost] rather than
/// its mana cost." Only the bestowed face's characteristics are asked whether it can be cast
/// that way ([CR 702.103d]): "When casting a spell bestowed, only its characteristics as
/// modified by the bestow ability are evaluated to determine if it can be cast."
///
/// [CR 702.103a]: https://yawgatog.com/resources/magic-rules/#R702103a
/// [CR 702.103d]: https://yawgatog.com/resources/magic-rules/#R702103d
///
/// Warp is a hand-only option ([CR 702.185a]): "You may cast this card from your hand by
/// paying [cost] rather than its mana cost".
///
/// [CR 702.185a]: https://yawgatog.com/resources/magic-rules/#R702185a
///
/// A face with no mana cost is cast only for an alternative cost ([CR 118.6]): "Some objects
/// have no mana cost. This represents an unpayable cost. ... attempting to pay an unpayable
/// cost is an illegal action." An alternative cost may still be paid for it ([CR 118.6a]):
/// "If an alternative cost is applied to an unpayable cost, including an effect that allows a
/// player to cast a spell without paying its mana cost, the alternative cost may be paid." So
/// such a face is never cast for {0}: a set that pays none of the face's alternative costs,
/// with no other alternative paid (`alternative`), is refused.
///
/// [CR 118.6]: https://yawgatog.com/resources/magic-rules/#R1186
/// [CR 118.6a]: https://yawgatog.com/resources/magic-rules/#R1186a
#[inline]
pub(super) fn option_sets<'a, const GRAVEYARD: bool>(
    face: &'a Face,
    alternative: bool,
    in_own_hand: impl Fn() -> bool + 'a,
    meets_condition: impl Fn(&crate::card::Condition) -> bool + 'a,
) -> impl Iterator<Item = Castings> + 'a {
    option_sets_for::<GRAVEYARD, false>(face, alternative, in_own_hand, meets_condition)
}

/// [`option_sets`], with `FORETOLD` saying whether the card is cast under a foretold
/// permission ([`foretold_sets`]): a const, so that the sets of other casts compile without it.
fn option_sets_for<'a, const GRAVEYARD: bool, const FORETOLD: bool>(
    face: &'a Face,
    alternative: bool,
    in_own_hand: impl Fn() -> bool + 'a,
    meets_condition: impl Fn(&crate::card::Condition) -> bool + 'a,
) -> impl Iterator<Item = Castings> + 'a {
    Castings::subsets(face).filter(move |&costs| {
        if costs.is_empty() {
            return !GRAVEYARD
                && !FORETOLD
                && !face.is_prototyped()
                && !face.is_bestowed()
                && (face.has_mana_cost || alternative)
                && !face.is_aftermath_half();
        }
        let mut alternatives = 0;
        let mut prototyped = false;
        let mut bestowed = false;
        let mut from_graveyard = false;
        let mut foretelling = false;
        for option in costs.paid(face) {
            // A face's permission to cast its card from a graveyard using one of its options,
            // as "You may cast this card from your graveyard using its blitz ability.", makes
            // that option a way to cast it from there.
            if GRAVEYARD && face.casts_self_using(Zone::Graveyard, option.option_kind()) {
                from_graveyard = true;
            }
            match option {
                // Only miracle's and madness's triggered abilities offer their costs
                // ([`only_sets`]), and
                // replicate and multikicker are chosen during casting
                // ([`CastStep::Replicate`]) rather than expanding priority options.
                CastingOption::Morph(_)
                | CastingOption::Fuse
                | CastingOption::Miracle(_)
                | CastingOption::Madness(_)
                | CastingOption::Replicate(_)
                | CastingOption::Multikicker(_) => {
                    return false;
                }
                CastingOption::Warp(_) if !in_own_hand() => return false,
                CastingOption::Alternative {
                    condition: Some(condition),
                    ..
                } if alternative || GRAVEYARD || !meets_condition(condition) => {
                    return false;
                }

                CastingOption::Prototype { .. } => prototyped = true,
                // Only the bestowed face is cast with bestow, and it only so (see CR 702.103a).
                CastingOption::Bestow(_) => bestowed = true,
                // Only a foretold card is cast for its foretell cost (`foretold_sets`).
                CastingOption::Foretell(_) if !FORETOLD => return false,
                CastingOption::Foretell(_) => foretelling = true,
                CastingOption::Escape { .. }
                | CastingOption::Flashback { .. }
                | CastingOption::Retrace
                | CastingOption::Disturb(_)
                | CastingOption::Aftermath
                    if !GRAVEYARD =>
                {
                    return false;
                }
                CastingOption::Flashback { .. } if !face.is_instant_or_sorcery() => return false,
                // Only the back face is cast with disturb, which its front prints and it lists
                // too ([`Face::casts_disturbed`]).
                CastingOption::Disturb(_) if !face.casts_disturbed() => return false,
                CastingOption::Escape { .. }
                | CastingOption::Flashback { .. }
                | CastingOption::Retrace
                | CastingOption::Disturb(_)
                | CastingOption::Aftermath => {
                    from_graveyard = true;
                }
                CastingOption::Kicker { .. }
                | CastingOption::Offspring(_)
                | CastingOption::Impending { .. }
                | CastingOption::Overload { .. }
                | CastingOption::Evoke { .. }
                | CastingOption::Dash(_)
                | CastingOption::Warp(_)
                | CastingOption::Alternative { .. }
                | CastingOption::Mutate { .. }
                | CastingOption::Bargain
                | CastingOption::Gift
                | CastingOption::Casualty(_)
                | CastingOption::Entwine { .. }
                | CastingOption::Buyback(_)
                | CastingOption::Blitz { .. }
                | CastingOption::Emerge { .. } => {}
            }
            alternatives += usize::from(option.is_alternative());
        }
        alternatives <= usize::from(!alternative)
            && foretelling == FORETOLD
            && prototyped == face.is_prototyped()
            && bestowed == face.is_bestowed()
            && from_graveyard == GRAVEYARD
            && (face.has_mana_cost || alternative || alternatives > 0)
            && (GRAVEYARD || !face.is_aftermath_half())
    })
}

/// Whether the spell of `entry`, cast with no payment of its mana cost if `free`, announces
/// an X ([`x_range_start`]). An ability's X is asked before anything else.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the cost of the face the spell is cast with"
)]
pub(super) fn announces_x<L: Layout>(t: &GameTable, entry: &StackEntry<L>, free: bool) -> bool {
    match entry.item {
        StackItem::Spell {
            card, face, costs, ..
        } => x_range_start(t.def(card).face(face), costs, free).is_some(),
        StackItem::Activated { .. } | StackItem::Triggered { .. } => false,
    }
}

/// A spell's total cost ([CR 601.2f]), the one place it is found, in the rule's order: "The
/// total cost is the mana cost or alternative cost (as determined in rule 601.2b), plus all
/// additional costs and cost increases, and minus all cost reductions." Then the effects that
/// set a minimum, which affect the total directly, last. `increase` is the generic mana of a
/// permission's cost increase, read of the permission before the spell is cast and of the
/// cost changes on the spell after; the rule changes in force add theirs
/// ([`rule_change::spell_cost`]). X counts at its announced value.
///
/// The total is locked in ([CR 601.2f]): "Once the total cost is determined, any effects that
/// directly affect the total cost are applied. Then the resulting total cost becomes 'locked
/// in.'" The casting machine reads it only before any of it is paid: the mana is paid first,
/// whole, and a spell's other parts after it read no total.
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn base_spell_cost(
    face: &Face,
    costs: Castings,
    x: u64,
    increase: u64,
    free: bool,
) -> ManaCost<u64> {
    let cost = if costs.is_empty() {
        mana_cost(face, free).map_generic(u64::from)
    } else {
        with_options(face, costs, free)
    };
    ManaCost {
        generic: cost
            .generic
            .saturating_add(increase)
            .saturating_add(u64::from(cost.x).saturating_mul(x)),
        x: 0,
        ..cost
    }
}

/// [`base_spell_cost`] with the rule changes in force, once the Phyrexian symbols the casting
/// `c` chose to pay with life, if it has chosen, are gone (`phyrexian::paying_life`).
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn spell_cost<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    spell: L::Slot,
    face: &Face,
    costs: Castings,
    x: u64,
    increase: u64,
    free: bool,
    c: &Casting<L>,
) -> Result<PaymentCost<L>, Full> {
    let mut cost = base_spell_cost(face, costs, x, increase, free);
    if t.can(Capability::CostedModes) {
        cost = chosen_mode_cost(s, spell, face, costs, cost);
    }
    if t.can(Capability::Splice) {
        cost = super::splice::add_costs(s, t, spell, cost);
    }
    if u64::from(cost.phyrexian()) | c.replicates.to_u64() | c.activation_reduction.to_u64() != 0 {
        return optional_spell_cost(s, t, player, spell, face, x, cost, c);
    }
    fit_cost::<L>(rule_change::spell_cost(s, t, player, spell, face, x, cost)?)
}

/// Include replicate's additional cost, and an emerge cost's reduction by the mana value of
/// the permanent chosen to be sacrificed for it ([`super::emerge`]), before applying spell
/// cost changes (see CR 601.2f).
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn optional_spell_cost<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    spell: L::Slot,
    face: &Face,
    x: u64,
    cost: ManaCost<u64>,
    c: &Casting<L>,
) -> Result<PaymentCost<L>, Full> {
    let mut cost = super::phyrexian::paying_life(cost, c);
    if !c.activation_reduction.is_zero() {
        cost = super::emerge::reduce(cost, c.activation_reduction.to_u64());
    }
    if c.replicates.is_zero() {
        return fit_cost::<L>(rule_change::spell_cost(s, t, player, spell, face, x, cost)?);
    }

    let cost = super::replicate::add_cost::<L::Mana>(face, cost, c.replicates.to_u64())?;
    let cost = rule_change::spell_cost(s, t, player, spell, face, x, cost)?;
    let generic = fit_generic::<L>(&cost)?;
    Ok(cost.map_generic(|_| generic))
}

/// Mode payments add to the base or alternative cost before taxes, discounts and minimums.
#[cold]
#[inline(never)]
fn chosen_mode_cost<L: Layout>(
    s: &State<L>,
    spell: L::Slot,
    face: &Face,
    castings: Castings,
    base: ManaCost<u64>,
) -> ManaCost<u64> {
    let picks = s.spell_modes(spell);
    if picks.is_empty() {
        return base;
    }
    face.spell_ability_with(castings)
        .and_then(vellum_card::Ability::modes)
        .map_or(base, |modal| add_mode_costs(base, modal, picks))
}

pub(super) fn add_mode_costs(
    base: ManaCost<u64>,
    modal: &vellum_card::Modal,
    picks: vellum_card::ModePicks,
) -> ManaCost<u64> {
    modal.chosen(picks).fold(base, |cost, mode| {
        cost.map_generic(|_| 0u8)
            .plus(mode.cost)
            .map_generic(|generic| cost.generic.saturating_add(u64::from(generic)))
    })
}

/// Checks the adjusted generic requirement after decreases and the minimum have applied.
#[inline]
pub(super) fn fit_cost<L: Layout>(cost: ManaCost<u64>) -> Result<PaymentCost<L>, Full> {
    let generic = fit_generic::<L>(&cost)?;
    Ok(L::Mana::from_printed(cost.map_generic(|_| generic)))
}

#[inline]
fn fit_generic<L: Layout>(cost: &ManaCost<u64, impl SymbolCount>) -> Result<L::Mana, Full> {
    let generic = i64::try_from(cost.generic).map_err(|_| Full::here())?;
    let generic = L::Mana::try_from_i64(generic).ok_or(Full::here())?;
    if std::mem::size_of::<L::Mana>() > 1
        && generic
            .to_u64()
            .checked_add(cost.payment_symbols())
            .is_none()
    {
        return Err(Full::here());
    }
    Ok(generic)
}

fn mana_cost(face: &Face, free: bool) -> ManaCost {
    if free {
        ManaCost::NONE
    } else if std::ptr::eq(face, &raw const FACE_DOWN) {
        // See CR 702.37c: "pay {3} rather than pay its mana cost."
        ManaCost::generic(3)
    } else {
        // CR 702.102c: "The total cost of a fused split spell includes the mana cost of
        // each half." Its combined characteristics provide that mana cost.
        face.cost
    }
}

/// The mana or alternative cost plus any chosen additional costs. Keep the option scans out of
/// the common path, which pays the mana cost directly.
#[cold]
#[inline(never)]
fn with_options(face: &Face, costs: Castings, free: bool) -> ManaCost<u64> {
    let mut cost = mana_cost(face, free);
    for o in costs.paid(face) {
        if o.is_alternative() {
            cost = o.cost();
        }
    }
    let mut generic = u64::from(cost.generic);
    for o in costs.paid(face).filter(|o| !o.is_alternative()) {
        generic += u64::from(o.cost().generic);
        cost = cost.plus(o.cost());
    }
    cost.map_generic(|_| generic)
}

/// The mana still to pay for the spell or ability being cast, once X is announced: its total
/// cost, less the generic mana objects paid for rather than mana ([`Casting::substituted`])
/// and the colored mana creatures paid for convoke ([`Casting::paid_colors`]).
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face of the stack entry being paid for"
)]
pub(super) fn total_cost<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    c: &Casting<L>,
) -> Result<PaymentCost<L>, Full> {
    let face = t.def(entry.card()).face(entry.face());
    Ok(match (entry.item, entry.ability()) {
        (StackItem::Spell { object, costs, .. }, _) => {
            let mut increase = s.cost_increase(object);
            if State::<L>::KEEPS_COMMAND_ZONE && c.from == Zone::Command {
                increase += super::commander::tax(s, object.slot);
            }
            let mut cost = spell_cost(
                s,
                t,
                c.player,
                object.slot,
                face,
                costs,
                entry.x.to_u64(),
                increase,
                c.free(),
                c,
            )?;
            // Cards delve exiled pay for generic mana of the locked-in total (see CR 702.66a),
            // as do creatures tapped for convoke (see CR 702.51a) and artifacts tapped for
            // improvise (see CR 702.126a), and creatures convoke tapped pay for symbols of
            // their colors.
            cost.generic -= L::Mana::from(c.substituted);
            if c.paid_colors != 0 {
                for (color, symbols) in cost.symbols.iter_mut().take(5).enumerate() {
                    *symbols -= L::Mana::from(c.paid(color));
                }
            }
            if !c.paid_hybrid.is_empty() {
                cost.hybrid = cost.hybrid.after_paying(c.paid_hybrid);
            }
            cost
        }
        (_, Some(ability)) => {
            let a = face.ability(ability);
            let mut printed = a.cost().mana;
            if t.can(Capability::AbilityCostReduction)
                && let Some(source) = entry.source().filter(|&o| s.is_current(o))
            {
                printed = super::power_up::powered_up(s, t, source.slot, a, printed);
            }
            let mut cost = printed.map_generic(|n| {
                u64::from(n).saturating_add(u64::from(printed.x).saturating_mul(entry.x.to_u64()))
            });
            if cost.phyrexian() > 0 {
                cost = super::phyrexian::paying_life(cost, c);
            }
            cost.x = 0;
            if t.can(Capability::AbilityCostReduction) {
                let source = entry.source().filter(|&o| s.is_current(o)).map(|o| o.slot);
                let reduction = c.activation_reduction.to_u64();
                cost.generic = ability_cost::reduced(s, t, c.player, source, a, &cost, reduction);
            }
            cost.generic -= u64::from(c.substituted);
            fit_cost::<L>(cost)?
        }
        (_, None) => unreachable!("an ability's entry names its ability"),
    })
}

/// The generic mana reduction before payment (see [CR 601.2f]). See [CR 118.7a]:
/// "Effects that reduce a cost by an amount of generic mana affect only the generic mana
/// component of that cost."
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
/// [CR 118.7a]: https://yawgatog.com/resources/magic-rules/#R1187a
#[cold]
#[inline(never)]
fn activation_reduction<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    ability: &Ability,
) -> Result<u32, Full> {
    match ability.cost_reduction() {
        Some(amount) => crate::interpret::amount_for(s, t, slot, player, *amount),
        None => Ok(0),
    }
}

/// The reduction to keep through payment. A fixed cost can use only the generic mana
/// printed on it. A cost with X can also use the reduction against the mana added by X.
#[cold]
#[inline(never)]
pub(super) fn locked_activation_reduction<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    ability: &Ability,
) -> Result<L::Mana, Full> {
    let own = activation_reduction(s, t, player, slot, ability)?;
    let rules = ability_cost::reductions(s, t, player, slot, ability);
    let mana = ability.cost().mana;
    let reduction = if mana.x == 0 {
        ability_cost::fixed_reduction(mana, own, rules)
    } else {
        own.saturating_add(rules.less)
    };
    L::Mana::try_from_u64(u64::from(reduction)).ok_or(Full::here())
}

/// The effective mana cost of an activation before a value for X has been chosen.
#[inline]
pub fn activation_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    ability: &Ability,
) -> Result<ManaCost, Full> {
    let cost = ability.cost().mana;
    if !t.can(Capability::AbilityCostReduction) {
        return Ok(cost);
    }
    let cost = super::power_up::powered_up(s, t, slot, ability, cost);
    let own = activation_reduction(s, t, player, slot, ability)?;
    let rules = ability_cost::reductions(s, t, player, slot, ability);
    let reduction = ability_cost::fixed_reduction(cost, own, rules);
    Ok(cost.map_generic(|n| n.saturating_sub(u8::try_from(reduction).unwrap_or(u8::MAX))))
}

/// What casting the card in `slot` from its owner's hand would cost now, when the rule
/// changes in force make that differ from its mana cost, as affinity for artifacts does; none
/// otherwise, and none without a rule change of that kind, so a game without one reads
/// nothing. X stays a symbol.
/// [CR 601.2f](https://yawgatog.com/resources/magic-rules/#R6012f): "The total cost is the
/// mana cost or alternative cost (as determined in rule 601.2b), plus all additional costs and
/// cost increases, and minus all cost reductions."
#[inline]
pub fn cost_in_hand<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<ManaCost<u64>> {
    if t.rules_of(RuleKind::SpellCost).is_empty() {
        return None;
    }
    changed_cost_in_hand(s, t, slot)
}

#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "the card in hand shows the cost of its face up, the one the client draws"
)]
fn changed_cost_in_hand<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<ManaCost<u64>> {
    let object = s.object(slot);
    if object.zone() != Zone::Hand {
        return None;
    }
    let player = object.owner()?;
    let face = s.copiable(slot).face(t);
    let printed = face.cost.map_generic(u64::from);
    let cost = rule_change::spell_cost(s, t, player, slot, face, 0, printed).ok()?;
    (cost != printed).then_some(cost)
}

/// The chosen-object cost the caster is paying and the words it reads through.
pub fn chosen_cost_being_paid<L: Layout>(
    s: &State<L>,
    t: &GameTable,
) -> Option<(CostAction, &'static Chosen, Words)> {
    let Pending::Casting(c) = s.pending() else {
        return None;
    };
    if !matches!(c.step, CastStep::Objects(_)) {
        return None;
    }
    let entry = top(s);
    let (action, chosen) = super::parts::part_being_paid(t, entry, c);
    Some((action, chosen, s.entry_words(entry)))
}

/// The total mana cost of the spell or ability being cast were its X announced as `x`; none
/// when nothing is being cast.
/// [CR 601.2f](https://yawgatog.com/resources/magic-rules/#R6012f): "The total cost is the
/// mana cost or alternative cost (as determined in rule 601.2b), plus all additional costs and
/// cost increases, and minus all cost reductions."
pub fn cost_being_cast<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    x: L::Count,
) -> Option<PaymentCost<L>> {
    match *s.pending() {
        Pending::Casting(c) => total_cost(
            s,
            t,
            &StackEntry {
                x,
                ..top(s).clone()
            },
            &c,
        )
        .ok(),
        Pending::None
        | Pending::PlayOrDraw { .. }
        | Pending::Mulligans
        | Pending::Discard
        | Pending::LegendRule { .. }
        | Pending::EnterPayingLife { .. }
        | Pending::DeclareAttackers { .. }
        | Pending::DeclareBlockers { .. }
        | Pending::CombatDamage { .. }
        | Pending::ExactCombatDamage(_)
        | Pending::Resolving(_)
        | Pending::StepActions(_)
        | Pending::TurnStart(_)
        | Pending::TurningFaceUp { .. }
        | Pending::OrderEntered { .. }
        | Pending::EnterChoosing { .. }
        | Pending::EnterPaying { .. }
        | Pending::ManaAction(_)
        | Pending::ManaColor { .. }
        | Pending::Outlet { .. }
        | Pending::ManaType(_)
        | Pending::ManaPrice { .. }
        | Pending::Companion { .. }
        | Pending::CompanionPayment { .. }
        | Pending::PayingToAttack { .. }
        | Pending::ArrangePiles { .. }
        | Pending::CommandZone { .. } => None,
    }
}

/// Whether the player casting the spell or ability in progress could pay its whole total cost
/// with what they have now, as when it was offered; false when nothing is being cast. It reads
/// the whole total cost even once part of it is paid, so after payment begins it is usually
/// false. The engine checks this only when it offers a cast, so a caller that edits a state in
/// the middle of a cast (a benchmark replacing cards with stand-ins) asks it again. A cost too
/// large to count is taken as payable.
/// [CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183): "A player can't pay a cost
/// without having the necessary resources to pay it fully."
pub fn cast_payable<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    let Pending::Casting(c) = s.pending() else {
        return false;
    };
    let entry = top(s);
    let Ok(cost) = total_cost(s, t, entry, c) else {
        return true;
    };
    Payability::of(s, t, entry)
        .covers(s, t, c, entry, cost)
        .unwrap_or(true)
}

/// What may not be spent paying for the entry being cast, before its other costs are paid: a
/// source that pays with itself, or a permanent chosen for a spell's emerge cost whose mana
/// abilities would move it ([`super::emerge::kept`]).
pub(super) fn spent_by_entry<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
) -> Bitboard<L::Slot> {
    match source_of(entry) {
        Some(source) => spent_by_cost(source, entry.ability_in(t).expect("an ability's entry")),
        None if t.can(Capability::MovesPermanentToCast) => super::emerge::kept(s, t, entry),
        None => Bitboard::EMPTY,
    }
}

/// What the payability of a cost for the entry being cast reads, found once for the many
/// costs a question tries.
pub(super) struct Payability<L: Layout> {
    exclude: Bitboard<L::Slot>,
    paying: mana::Paying<L>,
    other: Option<PermanentCost<L>>,
}

impl<L: Layout> Payability<L> {
    pub(super) fn of(s: &State<L>, t: &GameTable, entry: &StackEntry<L>) -> Payability<L> {
        Payability {
            exclude: spent_by_entry(s, t, entry),
            paying: mana::Paying::entry(s, t, entry),
            other: PermanentCost::of_entry(t, entry),
        }
    }

    /// The same, never spending any of `slots`.
    pub(super) fn excluding(mut self, slots: Bitboard<L::Slot>) -> Payability<L> {
        self.exclude |= slots;
        self
    }

    /// Whether the player casting `c` can pay `cost`, counting the creatures and artifacts
    /// convoke and improvise may tap.
    #[inline]
    pub(super) fn covers(
        &self,
        s: &State<L>,
        t: &GameTable,
        c: &Casting<L>,
        entry: &StackEntry<L>,
        cost: PaymentCost<L>,
    ) -> Result<bool, Full> {
        if cost.phyrexian() > 0 {
            return self.covers_paying_life(s, t, c, entry, cost);
        }
        if super::parts::forbids_mana(t, entry) {
            return convoke::entry_pays(s, t, c, cost);
        }
        let available = match &self.other {
            Some(other) => other.payable(s, t, cost, self.paying)?,
            None => match ActivationPayment::of_entry(s, t, entry, cost) {
                Some(payment) => payment.payable(s, t, cost)?,
                None => mana::payable(s, t, c.player, cost, self.exclude, self.paying)?,
            },
        };
        Ok(
            available
                || (t.can(Capability::PaysWithObjects) && convoke::entry_pays(s, t, c, cost)?),
        )
    }

    /// [`Payability::covers`] for a cost whose Phyrexian symbols are not yet chosen, as X is
    /// announced: payable if it is once some of them, as many as the player's life allows, are
    /// paid with 2 life each (see CR 107.4f).
    #[cold]
    #[inline(never)]
    fn covers_paying_life(
        &self,
        s: &State<L>,
        t: &GameTable,
        c: &Casting<L>,
        entry: &StackEntry<L>,
        cost: PaymentCost<L>,
    ) -> Result<bool, Full> {
        for life in 0..=mana::life_symbols(s, t, c.player, cost.phyrexian()) {
            if self.covers(s, t, c, entry, cost.paying_life(life))? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
