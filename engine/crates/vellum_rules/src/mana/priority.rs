//! Mana abilities activated on their own at priority, rather than by a payment's plan.
//!
//! Implements: none. Offers the activations of CR 605.3, which `mana::pay` implements.

use crate::bitboard::Bitboard;
use crate::card::{
    Ability, AbilityKind, ChosenKind, CostAction, ManaColor, ManaCost, ManaSet, ObjectAbility,
    Part, Prompt, Purpose, Timing,
};
use crate::decision::{Candidates, Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, index};
use crate::profile::Payment;
use crate::replacement::event::Sink;
use crate::state::{Derived, Pending, State};
use crate::table::{
    Capability, FaceFacts, GameTable, has_dynamic_kinds, is_instant_mana, is_outlet_mana,
    is_priced, is_sacrificed, is_simple, is_tap_with_mana_price, outlet_part, removed_counter,
};
use vellum_kernel::chosen::ChosenValue;
use vellum_kernel::reference::Permanent;

use super::KINDS;
use super::pay::activate_consuming;
use super::pool::Funds;
use super::production::activate_product;
use super::remembered::{self, Paying};
use super::solver::lowest_kind;
use super::sources::{
    allowed, alternative_ability, can_tap, controlled, is_alternative, sacrifice_without_tap,
    source,
};

/// A source with a priced ability or a dynamic choice of kinds offers its tap abilities
/// individually. The solver's aggregate of plain mana can omit or conflate these abilities.
#[cold]
#[inline(never)]
fn needs_ability_options<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    s.abilities(t, slot)
        .any(|(_, a)| is_priced(a) || has_dynamic_kinds(a))
}

/// An unrestricted tap ability offered by ability index because it has a product the
/// plain mana options cannot express, a condition the plain sources do not read ("Activate
/// only if ..."), or shares a source that needs individual options.
fn is_tap_product(a: &Ability, individual: bool) -> bool {
    is_simple(a)
        && a.timing() != Timing::AsInstant
        && (individual || a.produces() == ManaSet::NONE || a.condition().is_some())
}

fn has_tap_product<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    d: &crate::state::Derived<L>,
) -> bool {
    if !can_tap(s, player, slot, d) {
        return false;
    }
    let individual = needs_ability_options(s, t, slot);
    s.abilities(t, slot).any(|(ability, a)| {
        is_tap_product(a, individual)
            && allowed(s, t, slot, a, player, || s.ability_words(slot, ability))
            && !super::limits::used_up(s, slot, ability, a)
    })
}

/// Whether the source can be tapped for this ability at priority when its mana price is
/// payable. Its mana is unrestricted, and the cost may also sacrifice the source.
fn is_mana_priced(a: &Ability) -> bool {
    a.timing() != Timing::AsInstant && a.spend().is_none() && is_tap_with_mana_price(a)
}

/// Whether `ability` of the permanent in `slot`, `a`, is a mana ability whose cost removes a
/// counter from its source ([`removed_counter`]) that `player` can activate now: the source
/// has such a counter, can be tapped if the cost says {T}, and the ability's mana is
/// unrestricted.
fn is_counter_mana_now<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
) -> bool {
    removed_counter(a)
        .is_some_and(|kind| !vellum_kernel::Number::is_zero(s.counters_of(slot, kind)))
        && a.timing() != Timing::AsInstant
        && a.spend().is_none()
        && (!a.cost().does(CostAction::Tap) || can_tap(s, player, slot, s.derived(slot)))
        && allowed(s, t, slot, a, player, || s.ability_words(slot, ability))
        && !super::limits::used_up(s, slot, ability, a)
}

fn mana_price<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    a: &Ability,
) -> ManaCost {
    let mut price = crate::continuous::ability_cost::reduced_mana(s, t, player, slot, a);
    if crate::continuous::rule_change::spends_as_any_color(s, t, player, slot) {
        price = price.as_any_color();
    }
    price
}

#[allow(clippy::too_many_arguments)]
fn is_mana_priced_now<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    a: &Ability,
    words: &crate::card::Words,
    funds: &std::cell::OnceCell<Option<Funds<L>>>,
) -> bool {
    if !is_mana_priced(a) || !allowed(s, t, slot, a, player, || *words) {
        return false;
    }
    let price = mana_price(s, t, player, slot, a);
    funds
        .get_or_init(|| Funds::of(s, t, player).ok())
        .as_ref()
        .is_some_and(|f| {
            f.pays_without_outlets(s, t, price, Bitboard::single(slot), Paying::NOTHING)
        })
}

fn has_mana_priced<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    d: &crate::state::Derived<L>,
    funds: &std::cell::OnceCell<Option<Funds<L>>>,
) -> bool {
    if !can_tap(s, player, slot, d) {
        return false;
    }
    s.abilities(t, slot).any(|(ability, a)| {
        !super::limits::used_up(s, slot, ability, a)
            && is_mana_priced_now(
                s,
                t,
                player,
                slot,
                a,
                &s.ability_words(slot, ability),
                funds,
            )
    })
}

/// The standalone mana activations offered at priority, under manual payment or to the player
/// [`crate::Profile::taps_mana`] names
/// (see [CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a)): "A player may activate
/// an activated mana ability whenever they have priority". Otherwise tapping ahead of a
/// payment is dominated by tapping during it (§10), so nothing is offered.
///
/// One per kind of mana each available source makes, of each set of interchangeable objects
/// (§7.2), not of each class of sources: a player taps the permanent they mean, an Island
/// rather than the Mox Sapphire that makes the same mana. A list these would fill takes as
/// many as fit: tapping ahead is never needed, as a payment taps for itself.
pub fn standalone_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) {
    let mana_changes = t.can(Capability::ManaChanges) && s.has_mana_changes();
    let priced = t.can(Capability::PricedMana);
    let rich = priced || t.can(Capability::ManaChanges);
    let funds = std::cell::OnceCell::new();
    let alternatives = t.can(Capability::SacrificeAlternative);
    let sources = unlocked(s, t, player, |slot, d| {
        source(s, t, player, slot, d).is_some()
            || (mana_changes && super::changes::standalone_kinds(s, t, player, slot, d) != 0)
            || (alternatives && sacrifice_without_tap(s, t, player, slot).is_some())
            || (rich && has_tap_product(s, t, player, slot, d))
            || (priced && has_mana_priced(s, t, player, slot, d, &funds))
            || (priced
                && s.abilities(t, slot)
                    .any(|(ability, a)| is_counter_mana_now(s, t, player, slot, ability, a)))
    });
    let sources = crate::engine::collapse(s, sources);
    add_activations::<L, true>(s, t, player, out, sources);
    if t.can(Capability::HandMana) {
        super::hand::options(s, t, player, out);
    }
}

/// The mana abilities `player` may activate only while they have priority
/// ([`is_instant_mana`]), one option for each, for each set of interchangeable permanents
/// (§7.2). The mana solver never activates such an ability, so it is offered here whatever
/// the profile: "Activate only as an instant" lets it be activated at priority alone
/// (see [CR 117.1a]): "A player may cast an instant spell any time they have priority." A game
/// whose cards have none pays one test of the table.
///
/// [CR 117.1a]: https://yawgatog.com/resources/magic-rules/#R1171a
pub fn instant_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    if !t.can_either(Capability::InstantMana, Capability::PricedMana) {
        return Ok(());
    }
    list_instant_options(s, t, player, out)
}

/// [`instant_options`] in a game whose cards have an instant-only or priced mana ability.
/// Out of line.
#[cold]
#[inline(never)]
fn list_instant_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let has_instant = t.can(Capability::InstantMana);
    let has_priced = t.can(Capability::PricedMana);
    let instant = |slot: L::Slot| {
        // Each of its abilities: its own, a merged card's, and one granted or lent to it. In a
        // game with no instant-only mana ability, only an outlet is offered, which few faces
        // have.
        let abilities = if has_instant {
            s.abilities(t, slot)
        } else {
            super::sources::abilities_if(s, t, slot, FaceFacts::has_mana_beyond_tap)
        };
        abilities.filter(move |&(ability, a)| {
            // What the ability is first, which rules out nearly every one, then whether it
            // may be activated now.
            let is_instant = has_instant && is_instant_mana(a);
            let outlet = if has_priced { outlet_part(a) } else { None };
            if !is_instant && outlet.is_none() {
                return false;
            }
            let can_pay_tap =
                !a.cost().does(CostAction::Tap) || can_tap(s, player, slot, s.derived(slot));
            if !can_pay_tap
                || !allowed(s, t, slot, a, player, || s.ability_words(slot, ability))
                || super::limits::used_up(s, slot, ability, a)
            {
                return false;
            }
            is_instant
                || outlet.is_some_and(|(action, chosen)| {
                    !super::outlet::outlet_candidates(
                        s, t, player, slot, ability, a, action, &chosen,
                    )
                    .is_empty()
                })
        })
    };
    let objects = unlocked(s, t, player, |slot, _| instant(slot).next().is_some());
    Candidates::<L>::extend_options(out, crate::engine::collapse(s, objects), |out, slot| {
        for (ability, _) in instant(slot) {
            out.push(Opt::Activate { slot, ability })?;
        }
        Ok(())
    })
}

/// Activates `ability` of `permanent` on its own at priority. An instant-only ability
/// ([`is_instant_mana`]) that adds mana of any one color asks before paying its costs:
/// what paying shows changes none of the colors the player may choose.
pub(crate) fn begin_instant<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    ability: ObjectAbility,
) -> Result<(), Full> {
    let permanent = crate::zones::tokens::stack::split_permanent(s, permanent)?;
    let slot = permanent.slot();
    let printed = s
        .abilities(t, slot)
        .find(|&(a, _)| a == ability)
        .map(|(_, a)| a)
        .expect("an ability offered");
    // See CR 117.3c: "If a player has priority when they ... activate an ability ..., that player
    // receives priority afterward."
    s.reset_passes();
    super::limits::mark_used(s, slot, ability, printed)?;
    if let Some((action, chosen)) = outlet_part(printed) {
        return super::outlet::begin_outlet(
            s, t, sink, permanent, ability, printed, action, &chosen,
        );
    }
    if t.can(Capability::PricedMana) && is_mana_priced(printed) {
        return begin_priced(s, t, sink, permanent, ability, printed);
    }
    if t.can(Capability::PricedMana) && removed_counter(printed).is_some() {
        return activate_product(s, t, sink, permanent, ability, printed);
    }
    if is_tap_product(printed, true) {
        return activate_product(s, t, sink, permanent, ability, printed);
    }
    let (kinds, consume) = (printed.produces().colors, is_sacrificed(printed));
    if kinds.is_power_of_two() {
        let color = ManaColor::ALL[lowest_kind(kinds)];
        return activate_consuming(s, t, sink, permanent, color, consume);
    }
    s.ask(Pending::ManaColor { slot, ability });
    Ok(())
}

/// Begins activating a mana-priced mana ability at priority: pays its mana price as a nested
/// payment (with its own permanent excluded), then pays its other costs and floats its mana.
#[cold]
#[inline(never)]
fn begin_priced<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    ability: ObjectAbility,
    printed: &'static Ability,
) -> Result<(), Full> {
    let permanent = crate::zones::tokens::stack::split_permanent(s, permanent)?;
    let slot = permanent.slot();
    let player = s.controller(slot);
    let price = mana_price(s, t, player, slot, printed);
    if s.profile().payment != Payment::Manual {
        let greedy = s.profile().payment == Payment::Greedy;
        let exclude = Bitboard::single(slot);
        let plans = super::plans(s, t, sink, player, price, exclude, greedy, Paying::NOTHING)?;
        debug_assert!(
            !plans.is_empty(),
            "a mana-priced ability offered has a payable price"
        );
        if let Some(plan) = plans.only()
            && !crate::turn::stops::asks_payment(s, player)
        {
            super::pay(s, t, sink, player, price, exclude, plan, Paying::NOTHING)?;
            return activate_product(s, t, sink, permanent, ability, printed);
        }
    }
    s.ask(Pending::ManaPrice {
        slot,
        ability,
        remaining: price,
    });
    Ok(())
}

/// The question of paying `remaining` of a mana-priced mana ability activated at priority: a
/// payment plan, or under manual payment the next source or floating mana.
#[cold]
#[inline(never)]
pub(crate) fn mana_price_decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    remaining: ManaCost,
) -> Result<Decision<L>, Full> {
    let player = s.controller(slot);
    let exclude = Bitboard::single(slot);
    let (kind, part, list) = if s.profile().payment == Payment::Manual {
        (
            DecisionKind::ManaPayment,
            Part::Pick,
            super::manual_options(s, t, player, remaining, exclude, Paying::NOTHING)?,
        )
    } else {
        let plans = super::plans(
            s,
            t,
            sink,
            player,
            remaining,
            exclude,
            false,
            Paying::NOTHING,
        )?;
        let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
        for i in 0..plans.len() {
            list.push(Opt::Plan(index::<L>(i)))?;
        }
        (DecisionKind::PaymentPlan, Part::Plan, list)
    };
    Ok(Decision {
        player,
        decider: player,
        kind,
        candidates: Candidates::Options(list),
        prompt: Prompt::new(Purpose::Mana).cost(remaining).part(part),
        about: Bitboard::single(slot),
        filter: None,
    })
}

/// Applies an answer to [`Pending::ManaPrice`], finishing the mana-priced activation once its
/// price is fully paid.
#[cold]
#[inline(never)]
pub(crate) fn pay_mana_price<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    ability: ObjectAbility,
    remaining: ManaCost,
    option: Opt<L>,
) -> Result<(), Full> {
    let player = s.controller(slot);
    let exclude = Bitboard::single(slot);
    let remaining = if s.profile().payment == Payment::Manual {
        super::manual::manual_pay_price(s, t, sink, player, remaining, option, exclude)?
    } else {
        let Opt::Plan(i) = option else {
            unreachable!("a payment plan for a mana-priced ability");
        };
        let plans = super::plans(
            s,
            t,
            sink,
            player,
            remaining,
            exclude,
            false,
            Paying::NOTHING,
        )?;
        let plan = plans.get(i.into()).expect("an offered plan");
        super::pay(
            s,
            t,
            sink,
            player,
            remaining,
            exclude,
            plan,
            Paying::NOTHING,
        )?;
        ManaCost::NONE
    };
    if remaining.is_zero() {
        s.settle_question();
        let permanent = s
            .permanent_at(slot)
            .expect("the mana source being activated");
        let printed = s
            .abilities(t, slot)
            .find(|&(a, _)| a == ability)
            .map(|(_, a)| a)
            .expect("the mana ability being activated");
        activate_product(s, t, sink, permanent, ability, printed)
    } else {
        s.ask(Pending::ManaPrice {
            slot,
            ability,
            remaining,
        });
        Ok(())
    }
}

/// Activates the mana ability [`Pending::ManaColor`] asked about, of `permanent`, for the
/// color the answer `opt` names.
pub(crate) fn activate_chosen<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    ability: ObjectAbility,
    opt: Option<Opt<L>>,
) -> Result<(), Full> {
    let ChosenValue::Color(colors) = crate::interpret::catalog::value(ChosenKind::Color, opt)
    else {
        unreachable!("a color among a color's candidates");
    };
    let color = ManaColor::ALL[lowest_kind(colors.0)];
    let consume = s
        .abilities(t, permanent.slot())
        .any(|(id, printed)| id == ability && is_sacrificed(printed));
    activate_consuming(s, t, sink, permanent, color, consume)
}

/// Whether `ability` of the permanent in `slot` is a standalone mana ability offered as
/// `Opt::Activate` only to a seat `Profile::floats_for` names: a sacrifice alternative, a
/// `{T}`-only multi-term mana ability, or a mana-priced mana ability.
pub(crate) fn is_standalone_activate<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
) -> bool {
    is_alternative(s, t, slot, ability)
        || (t.can(Capability::SacrificeAlternative)
            && sacrifice_without_tap(s, t, s.controller(slot), slot)
                .is_some_and(|(id, _)| id == ability))
        || (t.can_either(Capability::PricedMana, Capability::ManaChanges)
            && s.abilities(t, slot).any(|(a, printed)| {
                a == ability
                    && (is_mana_priced(printed)
                        || removed_counter(printed).is_some()
                        || is_tap_product(
                            printed,
                            printed.produces() != ManaSet::NONE
                                && needs_ability_options(s, t, slot),
                        ))
            }))
}

/// Whether `ability` of the permanent in `slot` is a mana ability that priority offers as an
/// option of its own, which [`begin_instant`] activates rather than the casting steps: one
/// activated only as an instant, a `{T}`-only multi-term or mana-priced mana ability, or one
/// that sacrifices a source that also makes mana for {T} alone ([`is_alternative`]).
#[inline]
pub(crate) fn is_instant<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
) -> bool {
    (t.can_either(Capability::InstantMana, Capability::PricedMana)
        || t.can_either(Capability::SacrificeAlternative, Capability::ManaChanges))
        && is_priority_mana(s, t, slot, ability)
}

/// Checks the ability only in games that can offer one of these mana activations.
#[cold]
#[inline(never)]
fn is_priority_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
) -> bool {
    (t.can(Capability::InstantMana)
        && s.abilities(t, slot)
            .any(|(a, printed)| a == ability && is_instant_mana(printed)))
        || (t.can(Capability::PricedMana)
            && s.abilities(t, slot)
                .any(|(a, printed)| a == ability && is_outlet_mana(printed)))
        || is_standalone_activate(s, t, slot, ability)
}

/// Exact sources the human can activate before paying Waterbend, even when a twin
/// would make the same mana. see [CR 601.2g](https://yawgatog.com/resources/magic-rules/#R6012g):
/// "the player then has a chance to activate mana abilities".
pub(crate) fn waterbend_mana_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) {
    let sources = unlocked(s, t, player, |_, _| true);
    add_activations::<L, false>(s, t, player, out, sources);
}

/// The candidate mana sources `player` controls, leaving out any whose mana abilities a
/// rule stops. Games whose cards stop no mana ability skip the lock check.
#[inline]
fn unlocked<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    accepts: impl Fn(L::Slot, &Derived<L>) -> bool,
) -> Bitboard<L::Slot> {
    if t.can(Capability::ManaLocks) {
        let locked = super::sources::locked(s, t, player);
        if !locked.is_empty() {
            return controlled(s, player)
                .filter(|&(slot, d)| !locked.stops(slot, d) && accepts(slot, d))
                .map(|(slot, _)| slot)
                .collect();
        }
    }
    controlled(s, player)
        .filter(|&(slot, d)| accepts(slot, d))
        .map(|(slot, _)| slot)
        .collect()
}

/// Whether the untapped source `player` controls in `slot` makes mana for {T} alone and also
/// has a mana ability that sacrifices it ([`alternative_ability`]): a Treasure, whose one mana
/// ability sacrifices it, has none beside it.
fn is_alternative_source<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> bool {
    source(s, t, player, slot, s.derived(slot)).is_some_and(|(.., consumed)| !consumed)
        && alternative_ability(s, t, slot).is_some()
}

fn add_activations<L: Layout, const AT_PRIORITY: bool>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
    sources: Bitboard<L::Slot>,
) {
    let remembers = t.can(Capability::RemembersMana);
    let alternatives = t.can(Capability::SacrificeAlternative);
    let mana_changes = t.can(Capability::ManaChanges) && s.has_mana_changes();
    let priced = t.can(Capability::PricedMana);
    let rich = priced || t.can(Capability::ManaChanges);
    let funds = std::cell::OnceCell::new();
    // Tapping ahead is optional, so a full list keeps the options it already holds.
    let _full = Candidates::<L>::extend_options(out, sources, |out, slot| {
        let d = s.derived(slot);
        // Its restricted mana too: the mana remembers what it may be spent on.
        let more = if remembers && s.definition(slot).facts(t).has_restricted_mana {
            remembered::restricted_of_slot(s, t, player, slot, d).map_or(0, |r| r.kinds)
        } else {
            0
        };
        let individual = AT_PRIORITY && rich && needs_ability_options(s, t, slot);
        let plain = source(s, t, player, slot, d);
        let kinds = if individual {
            (if can_tap(s, player, slot, d) {
                s.intrinsic_mana(t, slot)
            } else {
                0
            }) | plain
                .filter(|&(.., consumed)| consumed)
                .map_or(0, |(kinds, ..)| kinds)
        } else {
            plain.map_or_else(
                || {
                    if mana_changes {
                        super::changes::standalone_kinds(s, t, player, slot, d)
                    } else {
                        0
                    }
                },
                |(kinds, ..)| kinds,
            )
        } | more;
        if kinds != 0 {
            for kind in (0..KINDS).filter(|&k| kinds & (1 << k) != 0) {
                let option = Opt::Mana {
                    slot,
                    color: ManaColor::ALL[kind],
                };
                out.push(option)?;
            }
        }
        if rich && can_tap(s, player, slot, d) {
            for (ability, a) in s.abilities(t, slot) {
                if a.kind() != AbilityKind::Mana {
                    continue;
                }
                let words = s.ability_words(slot, ability);
                let tap_product = is_tap_product(a, individual)
                    && allowed(s, t, slot, a, player, || words)
                    && !super::limits::used_up(s, slot, ability, a)
                    && (AT_PRIORITY
                        || !has_dynamic_kinds(a)
                        || super::changes::dynamic_kinds(s, t, slot, a, &words) == 0);
                if tap_product
                    || (priced
                        && !super::limits::used_up(s, slot, ability, a)
                        && is_mana_priced_now(s, t, player, slot, a, &words, &funds))
                {
                    out.push(Opt::Activate { slot, ability })?;
                }
            }
        }
        // A mana ability whose cost removes a counter, which need not tap its source.
        if priced {
            for (ability, a) in s.abilities(t, slot) {
                if is_counter_mana_now(s, t, player, slot, ability, a) {
                    out.push(Opt::Activate { slot, ability })?;
                }
            }
        }
        // A fixed sacrifice ability is still available when mana changes or another
        // ability route this source away from the plain solver.
        if alternatives
            && plain.is_none()
            && let Some((ability, _)) = sacrifice_without_tap(s, t, player, slot)
        {
            out.push(Opt::Activate { slot, ability })?;
        }
        // A source's mana ability that sacrifices it, beside the ones above
        // ([`sacrifice_alternative`]): an option of its own, as each kind above activates
        // another.
        if alternatives && is_alternative_source(s, t, player, slot) {
            let ability = alternative_ability(s, t, slot).expect("a source's alternative");
            out.push(Opt::Activate { slot, ability })?;
        }
        Ok(())
    });
}
