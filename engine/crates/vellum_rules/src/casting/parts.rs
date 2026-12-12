//! Paying the parts of a cost that are not mana (CR 601.2h): what is done to the object the
//! cost is on, and the one step in which a player chooses the objects a part is paid with.
//!
//! Implements: CR 118.1, CR 606.4
//!
//! [CR 118.1](https://yawgatog.com/resources/magic-rules/#R1181): "To pay a cost, a player
//! carries out the instructions specified by the spell, ability, or effect that contains that
//! cost." A cost's parts are data ([`CostPart`]), and a card table holds only the parts paid
//! here (`vellum_kernel`'s `payable`), so every other arm is unreachable.

use crate::bitboard::Bitboard;
use crate::card::{Castings, Chosen, CostAction, CostPart, Face, Measure, Prompt, Purpose};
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
use crate::table::{Capability, GameTable};
use crate::zones::counters;
use vellum_kernel::layout::PaymentCost;

use super::activation_payment::{self, ActivationPayment};
use super::convoke;
use super::costs::{graveyard_start, remember_cost_pick, total_cost};
use super::delve::{DELVE, DELVE_PART, delve_candidates, delve_most, delves};
use super::steps::{finish, pay_mana, top};

mod card_types;
mod eligibility;
mod materials;
mod moving;
mod substitutes;

use substitutes::substitute_options;
mod player_counters;
mod source;

pub(in crate::casting) use eligibility::payable_through;
use eligibility::power_of;
pub(crate) use eligibility::{candidates, candidates_through, payable, purpose};
pub(crate) use materials::materials_payable;
pub(crate) use player_counters::{
    counter_parts_fit, counter_payment_fits, pay_player_counter_count, pay_player_counters,
};

pub(super) use source::{pay_removing_source, reveal_activation_source};
use source::{pay_with_source, removes};

pub(crate) use moving::pay_with_all;

/// The part at `index` of the cost of the spell or ability `entry`, counting its parts that
/// are not mana from 0 in the order printed; at [`DELVE_PART`], delve's, and convoke's or
/// improvise's at theirs ([`convoke::part`]).
fn part_at<L: Layout>(
    t: &GameTable,
    entry: &StackEntry<L>,
    index: u8,
) -> Option<&'static CostPart> {
    part_listed(t, entry, index)
}

/// What is paid for the part at some index.
#[derive(Clone, Copy)]
enum Paid {
    /// The part itself, or the part of the alternative chosen of a choice of costs.
    Part(&'static CostPart),
    /// An alternative of mana alone, which the total cost has.
    Mana,
}

/// The part at `index`, with a choice of costs read as the alternative the casting `c` chose
/// ([`super::cost_choice::paid_part`]).
#[inline]
fn part_paid<L: Layout>(
    t: &GameTable,
    entry: &StackEntry<L>,
    c: &Casting<L>,
    index: u8,
) -> Option<Paid> {
    let part = part_at(t, entry, index)?;
    Some(if matches!(part, CostPart::OneOf(_)) {
        super::cost_choice::paid_part(part, c).map_or(Paid::Mana, Paid::Part)
    } else {
        Paid::Part(part)
    })
}

#[allow(clippy::disallowed_methods, reason = "the face being cast")]
fn part_listed<L: Layout>(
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
    match part_paid(t, entry, c, step(c).part) {
        Some(Paid::Part(CostPart::Chosen(action, chosen))) => (*action, chosen),
        Some(Paid::Part(CostPart::Materials(chosen))) => (CostAction::Exile, chosen),
        _ => unreachable!("a part paid with objects"),
    }
}

/// Where the casting at [`CastStep::Objects`], the step every function here but [`pay`] runs
/// in, has got to.
fn step<L: Layout>(c: &Casting<L>) -> PayingObjects<L> {
    let CastStep::Objects(paying) = c.step else {
        unreachable!("a casting paying with objects");
    };
    paying
}

/// `count` objects to pay with, as the [`PayingObjects`] step counts them, or [`Full`] where
/// that is more than it holds: Chord of Calling with an X in the hundreds and as many
/// creatures to convoke it, which only a game in `Large` reaches. Holding fewer would leave the
/// rest of the cost to mana the spell was never checked to have.
fn step_count(count: u64) -> Result<u8, Full> {
    u8::try_from(count).map_err(|_| Full::here())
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
            Measure::Count(_)
            | Measure::TotalPower(_)
            | Measure::ForMana
            | Measure::CardTypes(_)
            | Measure::AtLeast(_) => None,
        },
        CostPart::This(_)
        | CostPart::Loyalty(_)
        | CostPart::Life(_)
        | CostPart::PayCounters(..)
        | CostPart::OneOf(_)
        | CostPart::DiscardHand
        | CostPart::Materials(_) => None,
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
            // Some alternative's parts can be paid: its mana is the total cost's
            // ([`super::cost_choice::least_spell_cost`]).
            CostPart::OneOf(alternatives) => alternatives.iter().any(|cost| {
                super::cost_choice::parts_payable(s, t, player, slot, cost, s.words_of(slot))
            }),
            CostPart::This(_)
            | CostPart::Loyalty(_)
            | CostPart::DiscardHand
            | CostPart::Materials(_) => {
                unreachable!("the card table refuses a spell's cost the engine cannot pay")
            }
        };
        if !fits {
            return Ok(false);
        }
    }
    // An object can pay for only one part. A single part has already found enough objects.
    Ok(!shares_objects || moving::parts_share_enough(s, t, player, slot, face, costs))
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
    cost: PaymentCost<L>,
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
    mut cost: PaymentCost<L>,
    most: u8,
    objects: Bitboard<L::Slot>,
    exclude: Bitboard<L::Slot>,
    paying: mana::Paying<L>,
) -> Result<PaymentCost<L>, Full> {
    let sources = funds.sources_for(s, t, paying)?;
    let free = objects & !exclude & !sources;
    // None of these objects is a mana source. Only how many pay generic mana matters.
    let free = u8::try_from(free.count()).unwrap_or(u8::MAX);
    cost.generic -= L::Mana::from(most.min(free)).min(cost.generic);
    Ok(cost)
}

/// Whether the ability being activated pays its mana before its other costs. An ability that
/// sacrifices a chosen permanent pays its mana first, so a permanent it sacrifices may tap
/// for that mana. An ordinary activation cost can remove a spending permission. In a game with
/// that rule, pay the mana of a colored activation first, as the order in [CR 601.2h] permits.
/// Both depend on the game's capabilities, so the same ability can pay in a different order on
/// another table. False when no ability is being activated.
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
#[inline]
pub fn mana_before_parts<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    activation_payment::needs_planner(t)
        && top(s).ability_in(t).is_some_and(|ability| {
            let cost = ability.cost();
            cost.chosen_sacrifice().is_some()
                || (activation_payment::has_rule(t) && activation_payment::mana_before_parts(cost))
        })
}

/// Pays the parts of the cost from the part at `from` on, stopping at
/// one its player chooses objects for ([`CastStep::Objects`]); then turns to what follows
/// them. A spell pays mana first, as does an ability that sacrifices a chosen permanent or
/// uses a spending permission. Other abilities normally pay their parts before their mana. A spell pays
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
    if t.can(Capability::MovesPermanentToCast) && from == 0 && c.kind != CastKind::Activation {
        super::emerge::sacrifice(s, t, sink, &c)?;
    }
    super::phyrexian::pay_life(s, t, sink, &c, from)?;
    let mut index = from;
    while let Some(part) = part_paid(t, top(s), &c, index) {
        // An alternative of mana alone was paid with the mana.
        let Paid::Part(part) = part else {
            index += 1;
            continue;
        };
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
            CostPart::Chosen(_, chosen) | CostPart::Materials(chosen) => match chosen.measure {
                // A zero count needs no objects. Generic substitutions are paid with mana
                // after the other parts ([`pay_substitutes`]).
                Measure::Count(0) | Measure::ForGeneric(_) | Measure::ForMana => {}
                Measure::Count(n)
                | Measure::TotalPower(n)
                | Measure::CardTypes(n)
                | Measure::AtLeast(n) => {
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

/// A spell's own spending prohibition applies while it is being cast. See [CR 101.2]:
/// "When a rule or effect allows or directs something to happen, and another effect states
/// that it can’t happen, the “can’t” effect takes precedence."
///
/// [CR 101.2]: https://yawgatog.com/resources/magic-rules/#R1012
#[inline]
#[allow(clippy::disallowed_methods, reason = "reads the face being cast")]
pub(super) fn forbids_mana<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> bool {
    t.can(Capability::CantSpendMana)
        && entry.spell().is_some()
        && t.def(entry.card()).face(entry.face()).cant_spend_mana()
}

#[allow(clippy::disallowed_methods, reason = "reads the face being cast")]
pub(super) fn hit_spending_prohibition<L: Layout>(t: &GameTable, entry: &StackEntry<L>) {
    for ability in t.def(entry.card()).face(entry.face()).abilities {
        if ability.forbids_spending_mana() {
            crate::coverage::hit(ability);
        }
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
        let count = convoke::payable_count(part, total_cost(s, t, entry, &c)?);
        let left = step_count(count)?.min(most);
        c.step = CastStep::Objects(PayingObjects::start(part, left));
        if left > 0 && !substitute_options(s, t, &c)?.is_empty() {
            s.ask(Pending::Casting(c));
            return Ok(());
        }
        if part == DELVE_PART {
            return after_delve(s, t, sink, c);
        }
    }
    pay_mana(s, t, sink, c)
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
    if materials::is_materials(part_at(t, entry, paying.part)) {
        let words = s.entry_words(entry);
        let able = materials::candidates(s, t, c.player, itself(entry), chosen, words);
        return Ok(collapse(s, able & !picked));
    }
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

/// What a player is asked as they pay a keyword ability's cost whose shape another keyword's
/// shares: saddle's is crew's (see CR 702.171a), and station's (see CR 702.184a) taps one
/// creature, which any other cost would ask as a plain choice.
fn keyword_purpose<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> Option<Purpose> {
    let ability = entry.ability_in(t)?;
    if ability.saddle_value().is_some() {
        Some(Purpose::Saddle)
    } else if ability.is_station() {
        Some(Purpose::Station)
    } else {
        None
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
    // Craft's materials are never the craft permanent, which its cost exiles first: "exile".
    // Only a tap of creatures by power or of one creature can be saddle's or station's.
    let purpose = if materials::is_materials(part_at(t, entry, step(c).part)) {
        Purpose::ExileCost
    } else if action == CostAction::Tap
        && matches!(chosen.measure, Measure::TotalPower(_) | Measure::Count(1))
    {
        keyword_purpose(t, entry).unwrap_or_else(|| purpose(action, chosen))
    } else {
        purpose(action, chosen)
    };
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
            prompt.cost(total_cost(s, t, entry, c)?.prompt_cost()),
        ),
        // The total the part asks for, and what of it is still to pay.
        Measure::TotalPower(n) => (
            DecisionKind::ChooseObject,
            Candidates::Objects(choices(s, t, entry, c)?),
            prompt.count(u16::from(n)).most(u16::from(left)),
        ),
        // Blight's prompt carries how many counters the creature gets.
        Measure::Count(_) | Measure::AtLeast(_) => (
            DecisionKind::ChooseObject,
            Candidates::Objects(choices(s, t, entry, c)?),
            if let CostAction::PutCounters(_, n) = action {
                prompt.count(u16::from(n))
            } else {
                prompt
            }
            .most(u16::from(left)),
        ),
        Measure::CardTypes(n) => (
            DecisionKind::ChooseUpTo,
            Candidates::Options(card_types::answers(s, t, c)?),
            prompt.count(u16::from(n)).most(u16::from(left)),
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
        | CostAction::RemoveCounters(..)
        | CostAction::PutCounters(..)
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
        if paying.part == DELVE_PART {
            super::delve::link_exiled(s, t, sink, paying.chosen)?;
        }
        paying.chosen = Bitboard::EMPTY;
        c.step = CastStep::Objects(paying);
    }
    crate::continuous::layers::refresh(s, t, sink)?;
    if paying.part == DELVE_PART {
        return after_delve(s, t, sink, c);
    }
    pay_mana(s, t, sink, c)
}

/// After delve, convoke can pay the remaining mana symbols (see CR 702.51a).
#[allow(clippy::disallowed_methods, reason = "reads the face being cast")]
fn after_delve<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
) -> Result<(), Full> {
    let entry = top(s);
    if let StackItem::Spell { card, face, .. } = entry.item
        && convoke::part_of(t.def(card).face(face)) == Some(convoke::CONVOKE_PART)
    {
        let cost = total_cost(s, t, entry, &c)?;
        let left = step_count(convoke::payable_count(convoke::CONVOKE_PART, cost))?;
        if left > 0 && !convoke::options(s, t, &c, entry, cost)?.is_empty() {
            c.step = CastStep::Objects(PayingObjects::start(convoke::CONVOKE_PART, left));
            s.ask(Pending::Casting(c));
            return Ok(());
        }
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
        Measure::CardTypes(_) => return card_types::perform(s, t, sink, c, option),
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
                    convoke::pay_with(
                        s,
                        t,
                        sink,
                        &mut c,
                        slot,
                        Some(convoke::Symbol::Color(color.index())),
                    )?;
                    paying.left -= 1;
                }
                Some(Opt::ConvokeHybrid { slot, pair }) if convokes => {
                    convoke::pay_with(
                        s,
                        t,
                        sink,
                        &mut c,
                        slot,
                        Some(convoke::Symbol::Hybrid(pair)),
                    )?;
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
                        let slot = crate::zones::tokens::stack::split_one(s, slot)?;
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
            crate::continuous::layers::refresh(s, t, sink)?;
            if substitute_options(s, t, &c)?.is_empty() {
                return end_substitutes(s, t, sink, c);
            }
            s.ask(Pending::Casting(c));
            return Ok(());
        }
        Measure::TotalPower(_) => {
            // See CR 702.122b: "A creature 'crews a Vehicle' when it's tapped to pay the cost to
            // activate a Vehicle's crew ability."
            let slot =
                crate::zones::tokens::stack::split_one(s, object.expect("an object to pay with"))?;
            let power = power_of(s, slot);
            pay_with(s, t, sink, action, slot)?;
            // Remaining power requirement (crew/saddle) floors at 0 once met.
            paying.left -= u8::try_from(power.min(u64::from(paying.left)))
                .expect("bounded by the remaining cost");
        }
        Measure::Count(_) | Measure::AtLeast(_) => {
            // CR 601.2h: "The player pays the total cost." The cards stay where they are
            // until the last is chosen, then move at once ([`pay_with_all`]).
            let slot = object.expect("an object to pay with");
            let materials = materials::is_materials(part_at(t, top(s), paying.part));
            if chosen.zone == Zone::Graveyard && s.object(slot).zone() == Zone::Graveyard {
                remember_cost_pick(s.graveyard(c.player), &mut paying, slot);
            } else {
                let slot = crate::zones::tokens::stack::split_one(s, slot)?;
                paying.chosen.insert(slot);
            }
            paying.left -= 1;
            if paying.left == 0 && materials {
                let source = top(s).object().expect("a craft ability's source");
                materials::pay(s, t, sink, c.player, source, paying.chosen)?;
                paying.chosen = Bitboard::EMPTY;
            } else if paying.left == 0 {
                if keeps_paid(t, top(s)) {
                    record_paid(s, t, sink, action, paying.chosen)?;
                }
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

/// Whether `entry` is an activated ability whose effect reads what its cost took
/// ([`vellum_card::Objects::Paid`]), which the card table allows only of an ability whose
/// cost has one chosen part, of one object (`vellum_kernel`'s `payable::keeps_paid_object`).
#[inline]
fn keeps_paid<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> bool {
    t.can(Capability::ReadsPaid)
        && matches!(entry.item, StackItem::Activated { .. })
        && entry
            .ability_in(t)
            .is_some_and(vellum_card::Ability::names_paid)
}

/// Records on the ability being activated the one object its cost chose, before the cost
/// does its action to it ([CR 608.2k]): "If an ability's effect refers to a specific
/// untargeted object that has been previously referred to by that ability's cost or trigger
/// condition, it still affects that object even if the object has changed characteristics."
/// A permanent about to be sacrificed keeps its last-known information, which its effect
/// reads once it is gone (see CR 608.2h).
///
/// [CR 608.2k]: https://yawgatog.com/resources/magic-rules/#R6082k
#[cold]
#[inline(never)]
fn record_paid<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    action: CostAction,
    chosen: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let Some(slot) = chosen.sole() else {
        return Ok(());
    };
    if action == CostAction::Sacrifice
        && let Some(permanent) = s.permanent_at(slot)
    {
        crate::continuous::layers::refresh(s, t, sink)?;
        s.record_last_known(permanent)?;
    }
    let object = s.object_ref(slot);
    s.record_paid_object(object);
    Ok(())
}
