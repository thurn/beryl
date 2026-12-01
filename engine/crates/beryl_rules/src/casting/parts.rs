//! Paying the parts of a cost that are not mana (CR 601.2h): what is done to the object the
//! cost is on, and the one step in which a player chooses the objects a part is paid with.
//!
//! Implements: CR 118.1, CR 606.4
//!
//! [CR 118.1](https://yawgatog.com/resources/magic-rules/#R1181): "To pay a cost, a player
//! carries out the instructions specified by the spell, ability, or effect that contains that
//! cost." A cost's parts are data ([`CostPart`]), and a card table holds only the parts paid
//! here (`beryl_kernel`'s `payable`), so every other arm is unreachable.

use crate::bitboard::Bitboard;
use crate::card::{
    Castings, Chosen, CostAction, CostPart, Face, ManaCost, Measure, Prompt, Purpose,
};
use crate::decision::{Candidates, Decision, DecisionKind, OPTIONS, Opt};
use crate::engine::{collapse, collapse_in_order};
use crate::fixed::Full;
use crate::game::Game;
use crate::game::life;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::mana::{self, Funds};
use crate::replacement::event::{self, Sink};
use crate::state::{
    CastKind, CastStep, Casting, CounterKind, PayingObjects, Pending, StackEntry, StackItem, State,
    Zone,
};
use crate::table::GameTable;
use crate::zones::counters;

use super::activation_payment::{self, ActivationPayment};
use super::convoke;
use super::costs::{graveyard_start, remember_cost_pick, total_cost};
use super::delve::{DELVE, DELVE_PART, delve_candidates, delve_most, delves};
use super::steps::{finish, pay_mana, top};

mod eligibility;
mod moving;
mod player_counters;
mod source;

pub(in crate::casting) use eligibility::payable_through;
use eligibility::power_of;
pub(crate) use eligibility::{candidates, candidates_through, payable};
pub(crate) use player_counters::{counter_parts_fit, counter_payment_fits, pay_player_counters};

pub(super) use source::pay_removing_source;
use source::{pay_with_source, removes};

pub(crate) use moving::pay_with_all;

/// The part at `index` of the cost of the spell or ability `entry`, counting its parts that
/// are not mana from 0 in the order printed; at [`DELVE_PART`], delve's, and convoke's or
/// improvise's at theirs ([`convoke::part`]).
#[allow(clippy::disallowed_methods, reason = "the face being cast")]
fn part_at<L: Layout>(
    t: &GameTable,
    entry: &StackEntry<L>,
    index: u8,
) -> Option<&'static CostPart> {
    if index == DELVE_PART {
        return Some(&DELVE);
    }
    if let Some(part) = convoke::part(index) {
        return Some(part);
    }
    let index = usize::from(index);
    let StackItem::Spell {
        card, face, costs, ..
    } = entry.item
    else {
        let ability = entry.ability_in(t).expect("an ability's entry");
        return ability.cost().parts().get(index);
    };
    let face = t.def(card).face(face);
    // Most spells cost mana alone.
    if face.additional_cost.is_empty() && costs.is_empty() {
        return None;
    }
    moving::ordered_parts(face, costs).nth(index)
}

/// The object the cost of `entry` is on: the spell's card, or the ability's source.
fn itself<L: Layout>(entry: &StackEntry<L>) -> L::Slot {
    let object = entry
        .object()
        .expect("a spell's card or an activated ability's source");
    object.slot
}

/// The part being paid with objects, and what it does to them.
pub(super) fn part_being_paid<L: Layout>(
    t: &GameTable,
    entry: &StackEntry<L>,
    c: &Casting<L>,
) -> (CostAction, &'static Chosen) {
    match part_at(t, entry, step(c).part) {
        Some(CostPart::Chosen(action, chosen)) => (*action, chosen),
        _ => unreachable!("a part paid with objects"),
    }
}

/// Where the casting at [`CastStep::Objects`], the step every function here but [`pay`] runs
/// in, has got to.
fn step<L: Layout>(c: &Casting<L>) -> PayingObjects<L> {
    match c.step {
        CastStep::Objects(paying) => paying,
        CastStep::X
        | CastStep::Modes(_)
        | CastStep::TargetCount
        | CastStep::Target { .. }
        | CastStep::Plan
        | CastStep::Manual { .. }
        | CastStep::DivideDamage { .. }
        | CastStep::Outlet { .. } => unreachable!("a casting paying with objects"),
    }
}

/// The part of an ability's cost paid rather than generic mana, with its place among the
/// parts and the most mana it pays ([`Measure::ForGeneric`]). A card table holds no cost
/// with two.
pub(super) fn substitute(
    parts: &'static [CostPart],
) -> Option<(u8, CostAction, &'static Chosen, u8)> {
    parts.iter().zip(0..).find_map(|(part, index)| match part {
        CostPart::Chosen(action, chosen) => match chosen.measure {
            Measure::ForGeneric(n) => Some((index, *action, chosen, n)),
            Measure::Count(_) | Measure::TotalPower(_) | Measure::ForMana => None,
        },
        CostPart::This(_)
        | CostPart::Loyalty(_)
        | CostPart::Life(_)
        | CostPart::PayCounters(..)
        | CostPart::OneOf(_)
        | CostPart::DiscardHand => None,
    })
}

/// Whether `player` has the objects to pay every part of the cost of casting `face` of the
/// card in `slot` with the options `costs`.
pub(super) fn spell_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    costs: Castings,
) -> Result<bool, Full> {
    // Most faces are cast with no cost but mana.
    if face.additional_cost.is_empty() && costs.is_empty() {
        return Ok(true);
    }
    spell_parts_payable(s, t, player, slot, face, costs)
}

#[cold]
#[inline(never)]
fn spell_parts_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    costs: Castings,
) -> Result<bool, Full> {
    if moving::has_moving_parts(face, costs) {
        return moving::payable(s, t, player, slot, face, costs);
    }
    let mut has_object_cost = false;
    let mut shares_objects = false;
    for part in face.cost_parts(costs) {
        let fits = match part {
            CostPart::Chosen(action, chosen) => {
                shares_objects |= has_object_cost;
                has_object_cost = true;
                payable(s, t, player, slot, *action, chosen)
            }
            CostPart::Life(n) => life::can_pay(s, t, player, *n),
            CostPart::PayCounters(kind, _) => {
                counter_parts_fit(s, t, player, *kind, || face.cost_parts(costs))
            }
            CostPart::This(_)
            | CostPart::Loyalty(_)
            | CostPart::OneOf(_)
            | CostPart::DiscardHand => {
                unreachable!("the card table refuses a spell's cost the engine cannot pay")
            }
        };
        if !fits {
            return Ok(false);
        }
    }
    // An object can pay for only one part. A single part has already found enough objects.
    Ok(!shares_objects || parts_share_enough(s, t, player, slot, face, costs))
}

/// Whether the parts of the cost of casting `face` with the options `costs` that each take a
/// number of objects from one zone can all be paid together, each object paying for one part
/// ([CR 601.2h]): "The player pays the total cost. ... Partial payments are not allowed."
/// Abhorrent Oculus cast with escape takes six cards from its caster's graveyard and three
/// others, so it needs nine.
/// [`payable`] answers for each part alone. Here every set of the parts that share a zone
/// must have, among the objects any of them accepts, as many as the set's parts take
/// together. By Hall's theorem that is exactly when the objects can be shared out. A spell
/// has at most a few parts, so the sets are few.
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
fn parts_share_enough<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    costs: Castings,
) -> bool {
    const MOST: usize = 8;
    let mut counted: [(Zone, u32, Bitboard<L::Slot>); MOST] =
        [(Zone::Graveyard, 0, Bitboard::EMPTY); MOST];
    let mut len = 0;
    for part in face.cost_parts(costs) {
        if let CostPart::Chosen(action, chosen) = part
            && let Measure::Count(n) = chosen.measure
            && len < MOST
        {
            let cards = candidates(s, t, player, slot, *action, chosen);
            counted[len] = (chosen.zone, u32::from(n), cards);
            len += 1;
        }
    }
    len < 2 || moving::costs_fit(&counted[..len])
}

/// Whether `player` can pay `cost`, paying up to `most` of its generic mana with one of
/// `objects` each rather than with mana (see CR 701.67a), and with none of `exclude`. An object
/// that makes no mana now pays as much as it ever can, so those pay first; a mana source
/// pays at least as much tapped for mana, so it never needs to.
#[allow(clippy::too_many_arguments)]
pub(super) fn payable_with_substitutes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    funds: &Funds<L>,
    cost: ManaCost<L::Mana>,
    most: u8,
    objects: Bitboard<L::Slot>,
    exclude: Bitboard<L::Slot>,
    paying: mana::Paying<L>,
) -> bool {
    after_free_substitutes(s, t, funds, cost, most, objects, exclude, paying)
        // The payment scan will widen the game if it needs more restricted sources.
        .map_or(true, |cost| funds.pays_for(s, t, cost, exclude, paying))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn after_free_substitutes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    funds: &Funds<L>,
    mut cost: ManaCost<L::Mana>,
    most: u8,
    objects: Bitboard<L::Slot>,
    exclude: Bitboard<L::Slot>,
    paying: mana::Paying<L>,
) -> Result<ManaCost<L::Mana>, Full> {
    let sources = funds.sources_for(s, t, paying)?;
    let free = objects & !exclude & !sources;
    // None of these objects is a mana source. Only how many pay generic mana matters.
    let free = u8::try_from(free.count()).unwrap_or(u8::MAX);
    cost.generic -= L::Mana::from(most.min(free)).min(cost.generic);
    Ok(cost)
}

/// An ordinary activation cost can remove a spending permission. In a game with that
/// rule, pay the mana of a colored activation first, as the order in [CR 601.2h] permits.
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
#[inline]
pub(super) fn mana_before_parts<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    activation_payment::has_rule(t)
        && top(s)
            .ability_in(t)
            .is_some_and(|ability| activation_payment::mana_before_parts(ability.cost()))
}

/// Pays the parts of the cost from the part at `from` on, stopping at
/// one its player chooses objects for ([`CastStep::Objects`]); then turns to what follows
/// them. An ability's parts are paid before its mana and a spell's after it, so a spell's
/// caster sees the mana spent before choosing the cards it also costs. A spell pays
/// sacrifices and discards before the other parts, since they may supply cards to exile.
///
/// [CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h): "The player pays the
/// total cost. First, they pay all costs that don't involve random elements or moving objects
/// from the library to a public zone, in any order." The solver never taps a source that pays
/// with itself (`spent_by_entry`). An ability's sacrifice of its own source is still paid after
/// its mana ([`pay_removing_source`]): what other sources make may depend on it, as Reflecting
/// Pool's "any type that a land you control could produce" does on a land that sacrifices
/// itself, and the player may activate those mana abilities first ([CR 601.2g]): "the player
/// then has a chance to activate mana abilities". That is the order the payability check
/// assumes, since it reads the sources with the source still on the battlefield.
///
/// [CR 601.2g]: https://yawgatog.com/resources/magic-rules/#R6012g
pub(super) fn pay<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
    from: u8,
) -> Result<(), Full> {
    // Paying changes the state, so each read of the entry borrows it anew.
    let mana_paid = c.kind != CastKind::Activation || mana_before_parts(s, t);
    let mut index = from;
    while let Some(part) = part_at(t, top(s), index) {
        match *part {
            CostPart::This(action) if !mana_paid && removes(action) => {}
            CostPart::This(action) => pay_with_source(s, t, sink, action)?,
            CostPart::Loyalty(n) => {
                // CR 606.4: "The cost to activate a loyalty ability of a permanent is to put
                // on or remove from that permanent a certain number of loyalty counters".
                let source = top(s).object().expect("an activated ability's source");
                let Some(source) = s.permanent(source) else {
                    index += 1;
                    continue;
                };
                let (game, amount) = (&mut Game::new(s, t, sink), n.unsigned_abs());
                if n > 0 {
                    // A cost puts these counters, not an effect, so a replacement of only
                    // the counters an effect puts does not apply.
                    counters::add(game, source, CounterKind::Loyalty, amount.into(), false)?;
                } else if n < 0 {
                    counters::remove(game, source, CounterKind::Loyalty, amount.into())?;
                }
            }
            CostPart::Chosen(_, chosen) => match chosen.measure {
                // A zero count needs no objects. Generic substitutions are paid with mana
                // after the other parts ([`pay_substitutes`]).
                Measure::Count(0) | Measure::ForGeneric(_) | Measure::ForMana => {}
                Measure::Count(n) | Measure::TotalPower(n) => {
                    c.step = CastStep::Objects(PayingObjects::start(index, n));
                    s.ask(Pending::Casting(c));
                    return Ok(());
                }
            },
            CostPart::PayCounters(kind, n) => {
                let player = top(s).controller();
                pay_player_counters(s, sink, player, kind, n);
            }
            CostPart::Life(n) => {
                // See CR 119.4: "If a player pays life, the payment is subtracted from their life
                // total; in other words, the player loses that much life". The player who
                // pays is the one casting the spell or activating the ability.
                let player = top(s).controller();
                life::lose(&mut Game::new(s, t, sink), player, L::Life::from(n))?;
            }
            // Only a mana ability activated as an instant discards its controller's hand,
            // and it never goes on the stack (`mana::activate` pays it).
            CostPart::OneOf(_) | CostPart::DiscardHand => {
                unreachable!("the card table refuses a cost the engine cannot pay")
            }
        }
        index += 1;
    }
    if mana_paid {
        finish(s, t, sink, c)
    } else {
        pay_substitutes(s, t, sink, c)
    }
}

/// Turns to the mana of an ability or a spell: first the part of its cost that may be paid
/// rather than generic mana, if it has one and there is a choice to make, then the mana
/// itself. A spell's is delve's, whose cards pay for generic mana of the total cost once it
/// is locked in ([CR 601.2h]): "The player pays the total cost."
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
#[allow(clippy::disallowed_methods, reason = "the face being cast")]
pub(super) fn pay_substitutes<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
) -> Result<(), Full> {
    let entry = top(s);
    let found = match entry.item {
        StackItem::Spell {
            card, face, costs, ..
        } => {
            let face = t.def(card).face(face);
            if delves(face) {
                let cards = delve_candidates(s, t, c.player, itself(entry));
                Some((DELVE_PART, delve_most(face, costs, cards)))
            } else {
                convoke::part_of(face).map(|part| (part, u8::MAX))
            }
        }
        StackItem::Activated { .. } | StackItem::Triggered { .. } => substitute(
            entry
                .ability_in(t)
                .expect("an ability's entry")
                .cost()
                .parts(),
        )
        .map(|(part, _, _, most)| (part, most)),
    };
    if let Some((part, most)) = found {
        let left = most.min(convoke::payable_count(part, total_cost(s, t, entry, &c)?));
        c.step = CastStep::Objects(PayingObjects::start(part, left));
        if left > 0 && !substitute_options(s, t, &c)?.is_empty() {
            s.ask(Pending::Casting(c));
            return Ok(());
        }
    }
    pay_mana(s, t, sink, c)
}

/// The answers while paying generic mana with objects (see CR 701.67a): tap one more, while the
/// rest stays payable, or pay what is left with mana, when it can be. Interchangeable ones
/// are one answer (§7.2). The human can also activate a mana ability
/// ([CR 601.2g](https://yawgatog.com/resources/magic-rules/#R6012g)): "the player then has a
/// chance to activate mana abilities". Empty when there is no choice to make.
fn substitute_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let entry = top(s);
    let cost = total_cost(s, t, entry, c)?;
    let activation = ActivationPayment::of_entry(t, entry, cost);
    let mut objects: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let paying_objects = step(c);
    let left = paying_objects.left;
    let (action, chosen) = part_being_paid(t, entry, c);
    if chosen.measure == Measure::ForMana {
        return convoke::options(s, t, c, entry, cost);
    }
    if left > 0 {
        let able = candidates_through(
            s,
            t,
            c.player,
            itself(entry),
            action,
            chosen,
            s.entry_words(entry),
        ) & !paying_objects.chosen;
        let mut fewer = cost;
        fewer.generic -= L::Mana::from(1);
        let funds = Funds::of(s, t, c.player)?;
        // Cards from a graveyard are chosen from the bottom up (see `choices`): each set is
        // one sequence of answers, and a card leaves only those above it to choose after.
        let graveyard = s.graveyard(c.player);
        let from = graveyard_start(graveyard, &paying_objects);
        let (offered, above) = if chosen.zone == Zone::Graveyard {
            let order = graveyard.get(from..).unwrap_or_default();
            let offered = collapse_in_order(s, order.iter().copied().filter(|&g| able.contains(g)));
            (offered, Some(order))
        } else {
            (collapse(s, able), None)
        };
        Candidates::<L>::extend_options(&mut objects, offered, |out, slot| {
            let rest = Bitboard::single(slot);
            let later = match above {
                Some(order) => {
                    let i = order
                        .iter()
                        .position(|&g| g == slot)
                        .expect("in the graveyard");
                    order[i + 1..]
                        .iter()
                        .copied()
                        .filter(|&g| able.contains(g))
                        .collect()
                }
                None => able,
            };
            let paying = mana::Paying::entry(s, t, entry);
            let keeps = if let Some(activation) = &activation {
                let after = super::outlets::simulate(s, t, |after, sink| {
                    pay_with(after, t, sink, action, slot)
                })?;
                let reduced = after_free_substitutes(
                    &after,
                    t,
                    &funds,
                    fewer,
                    left - 1,
                    later,
                    activation.exclude | rest,
                    paying,
                )?;
                activation.payable(&after, t, reduced)?
            } else {
                payable_with_substitutes(s, t, &funds, fewer, left - 1, later, rest, paying)
            };
            if keeps {
                out.push(Opt::Object(slot))?;
            }
            Ok(())
        })?;
    }
    // Delve chooses cards before making mana. With only generic symbols, tapping a source
    // for mana preserves at least as much payment as leaving it untapped.
    let may_activate =
        action == CostAction::Tap && s.profile().taps_mana == Some(c.player) && c.substituted == 0;
    let manual_mana =
        may_activate && cost.symbols.iter().all(|&n| n == 0) && cost.hybrid.is_empty();
    if objects.is_empty() && !manual_mana {
        return Ok(out);
    }
    if substitute_mana_payable(s, t, entry, cost, activation.as_ref())? {
        out.push(Opt::Done)?;
    }
    for &o in objects.iter() {
        out.push(o)?;
    }
    // Append the mana choices so existing candidate indices hold.
    if manual_mana {
        mana::waterbend_mana_options(s, t, c.player, &mut out);
    } else if may_activate && !objects.is_empty() && convoke::improvises(action, chosen) {
        convoke::improvise_mana(s, t, c, cost, &objects, &mut out)?;
    }
    if out.as_slice() == [Opt::Done] {
        return Ok(Default::default());
    }
    Ok(out)
}

fn substitute_mana_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    cost: ManaCost<L::Mana>,
    activation: Option<&ActivationPayment<L>>,
) -> Result<bool, Full> {
    if let Some(activation) = activation {
        return activation.payable(s, t, cost);
    }
    mana::payable(
        s,
        t,
        entry.controller(),
        cost,
        Bitboard::EMPTY,
        mana::Paying::entry(s, t, entry),
    )
}

/// The objects the step may choose next, one of each set of interchangeable ones (§7.2).
/// From a graveyard: the cards from position `graveyard_from` up that leave enough above
/// them for the `left - 1` still to choose after, the lowest of interchangeable ones, which
/// leaves every choice the others would. So every set of cards is one sequence of answers,
/// and a graveyard with no more cards than the cost takes asks nothing.
fn choices<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    c: &Casting<L>,
) -> Result<Bitboard<L::Slot>, Full> {
    let (action, chosen) = part_being_paid(t, entry, c);
    let paying = step(c);
    let PayingObjects {
        chosen: picked,
        left,
        ..
    } = paying;
    let able = candidates_through(
        s,
        t,
        c.player,
        itself(entry),
        action,
        chosen,
        s.entry_words(entry),
    ) & !picked;
    let completable = moving::completable_choices(s, t, entry, c.player, &paying, able)?;
    Ok(match (chosen.measure, chosen.zone) {
        (Measure::Count(_), Zone::Graveyard) => {
            let graveyard = s.graveyard(c.player);
            let last = graveyard
                .iter()
                .enumerate()
                .rev()
                .filter(|&(_, &slot)| able.contains(slot))
                .nth(usize::from(left) - 1)
                .expect("enough cards to pay the cost")
                .0;
            collapse_in_order(
                s,
                graveyard[graveyard_start(graveyard, &paying)..=last]
                    .iter()
                    .copied()
                    .filter(|&slot| completable.contains(slot)),
            )
        }
        _ => collapse(s, completable),
    })
}

/// What a player is asked as they choose the objects of a part: the prompts that exist are
/// crew's, a waterbend cost's, delve's and the objects taken by other costs.
pub(crate) fn purpose(action: CostAction, chosen: &Chosen) -> Purpose {
    match (action, chosen.measure) {
        (CostAction::Tap, Measure::TotalPower(_)) => Purpose::Crew,
        (CostAction::Tap, Measure::ForMana) => Purpose::Convoke,
        (CostAction::Tap, Measure::ForGeneric(_)) if convoke::improvises(action, chosen) => {
            Purpose::Improvise
        }
        (CostAction::Tap, Measure::ForGeneric(_)) => Purpose::Waterbend,
        (CostAction::Exile, Measure::ForGeneric(_)) => Purpose::Delve,
        (CostAction::Exile, Measure::Count(_)) if chosen.other => Purpose::ExileOtherCost,
        (CostAction::Exile, Measure::Count(_)) => Purpose::ExileCost,
        (CostAction::ReturnToHand, Measure::Count(_)) => Purpose::ReturnToHandCost,
        (CostAction::Sacrifice | CostAction::Tap, Measure::Count(_)) => Purpose::Choose,
        (CostAction::Discard, Measure::Count(_)) => Purpose::Discard,
        _ => unreachable!("the card table refuses a cost the engine cannot pay"),
    }
}

/// The question of [`CastStep::Objects`].
pub(super) fn decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<Decision<L>, Full> {
    let entry = top(s);
    let (action, chosen) = part_being_paid(t, entry, c);
    let purpose = purpose(action, chosen);
    let (prompt, left) = (Prompt::new(purpose), step(c).left);
    let (kind, candidates, prompt) = match chosen.measure {
        // Delve's cards, picked one at a time up to the generic mana left, with an end once
        // mana can pay the rest: Arena's chooser of graveyard cards, "Submit 2".
        Measure::ForGeneric(_) if action == CostAction::Exile => (
            DecisionKind::ChooseUpTo,
            Candidates::Options(substitute_options(s, t, c)?),
            prompt.most(u16::from(left)),
        ),
        // Each object pays one generic mana, or for convoke one mana of its color, or the
        // rest is paid with mana.
        Measure::ForGeneric(_) | Measure::ForMana => (
            DecisionKind::ManaPayment,
            Candidates::Options(substitute_options(s, t, c)?),
            prompt.cost(
                total_cost(s, t, entry, c)?
                    .map_generic(beryl_kernel::UnsignedNumber::to_u8_saturating),
            ),
        ),
        // The total the part asks for, and what of it is still to pay.
        Measure::TotalPower(n) => (
            DecisionKind::ChooseObject,
            Candidates::Objects(choices(s, t, entry, c)?),
            prompt.count(u16::from(n)).most(u16::from(left)),
        ),
        Measure::Count(_) => (
            DecisionKind::ChooseObject,
            Candidates::Objects(choices(s, t, entry, c)?),
            prompt.most(u16::from(left)),
        ),
    };
    Ok(Decision {
        player: c.player,
        decider: c.player,
        kind,
        candidates,
        prompt,
        about: Bitboard::EMPTY,
        filter: None,
    })
}

/// Does the part's action to the object chosen for it.
fn pay_with<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    action: CostAction,
    slot: L::Slot,
) -> Result<(), Full> {
    match action {
        CostAction::Tap => match s.permanent_at(slot) {
            Some(permanent) => event::set_tapped(s, t, sink, permanent, true),
            None => Ok(()),
        },
        CostAction::Sacrifice
        | CostAction::Discard
        | CostAction::Exile
        | CostAction::Reveal
        | CostAction::RemoveCounter(_)
        | CostAction::ReturnToHand => {
            unreachable!("the card table refuses a cost the engine cannot pay")
        }
    }
}

/// Ends paying generic mana with objects: the cards chosen to exile go at once, and the rest
/// of the cost is paid with mana.
fn end_substitutes<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
) -> Result<(), Full> {
    let mut paying = step(&c);
    if !paying.chosen.is_empty() {
        let (action, chosen) = part_being_paid(t, top(s), &c);
        pay_with_all(s, t, sink, action, chosen, c.player, paying.chosen)?;
        paying.chosen = Bitboard::EMPTY;
        c.step = CastStep::Objects(paying);
    }
    pay_mana(s, t, sink, c)
}

/// Applies an answer to [`CastStep::Objects`]: the object chosen pays, and the part is asked
/// again until it is paid.
pub(super) fn perform<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
    option: Option<Opt<L>>,
    object: Option<L::Slot>,
) -> Result<(), Full> {
    let (action, chosen) = part_being_paid(t, top(s), &c);
    let mut paying = step(&c);
    match chosen.measure {
        Measure::ForGeneric(_) | Measure::ForMana => {
            // See CR 701.67a: "you may tap an untapped artifact or creature you control rather
            // than pay that mana." see CR 702.66a: "you may exile a card from your graveyard
            // rather than pay that mana." The cards stay in the graveyard until the last is
            // chosen, then go to exile at once ([`end_substitutes`]).
            let convokes = chosen.measure == Measure::ForMana;
            match option {
                // See CR 702.51a: "you may tap an untapped creature of that color you control
                // rather than pay that mana."
                Some(Opt::Mana { slot, color }) if convokes => {
                    convoke::pay_with(s, t, sink, &mut c, slot, Some(color))?;
                    paying.left -= 1;
                }
                Some(Opt::Object(slot)) if convokes => {
                    convoke::pay_with(s, t, sink, &mut c, slot, None)?;
                    paying.left -= 1;
                }
                Some(Opt::Mana { slot, color }) => {
                    if let Some(permanent) = s.permanent_at(slot) {
                        mana::activate(s, t, sink, permanent, color)?;
                    }
                }
                Some(Opt::Object(slot)) => {
                    if action == CostAction::Exile {
                        remember_cost_pick(s.graveyard(c.player), &mut paying, slot);
                    } else {
                        pay_with(s, t, sink, action, slot)?;
                    }
                    c.substituted += 1;
                    paying.left -= 1;
                }
                _ => {
                    c.step = CastStep::Objects(paying);
                    return end_substitutes(s, t, sink, c);
                }
            }
            c.step = CastStep::Objects(paying);
            if substitute_options(s, t, &c)?.is_empty() {
                return end_substitutes(s, t, sink, c);
            }
            s.ask(Pending::Casting(c));
            return Ok(());
        }
        Measure::TotalPower(_) => {
            // See CR 702.122b: "A creature 'crews a Vehicle' when it's tapped to pay the cost to
            // activate a Vehicle's crew ability."
            let slot = object.expect("an object to pay with");
            let power = power_of(s, slot);
            pay_with(s, t, sink, action, slot)?;
            // Remaining power requirement (crew/saddle) floors at 0 once met.
            paying.left -= u8::try_from(power.min(u64::from(paying.left)))
                .expect("bounded by the remaining cost");
        }
        Measure::Count(_) => {
            // CR 601.2h: "The player pays the total cost." The cards stay where they are
            // until the last is chosen, then move at once ([`pay_with_all`]).
            let slot = object.expect("an object to pay with");
            if chosen.zone == Zone::Graveyard {
                remember_cost_pick(s.graveyard(c.player), &mut paying, slot);
            } else {
                paying.chosen.insert(slot);
            }
            paying.left -= 1;
            if paying.left == 0 {
                pay_with_all(s, t, sink, action, chosen, c.player, paying.chosen)?;
                paying.chosen = Bitboard::EMPTY;
            }
        }
    }
    if paying.left == 0 && !matches!(chosen.measure, Measure::ForGeneric(_)) {
        return pay(s, t, sink, c, paying.part + 1);
    }
    c.step = CastStep::Objects(paying);
    s.ask(Pending::Casting(c));
    Ok(())
}
