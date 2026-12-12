//! A choice of costs ([`CostPart::OneOf`]): which of its alternatives a spell's additional cost
//! or an ability's cost is paid with, chosen once the spell or ability is announced and before
//! its total cost is determined.
//!
//! Implements: CR 701.68b
//!
//! The player announces it with the other costs they intend to pay (see [CR 601.2b]): "If the
//! spell has alternative or additional costs that will be paid as it's being cast such as
//! buyback or kicker costs (see rules 118.8 and 118.9), the player announces their intentions
//! to pay any or all of those costs (see rule 601.2f)." The chosen alternative's mana is then
//! part of the total cost (see [CR 601.2f]): "The total cost is the mana cost or alternative
//! cost (as determined in rule 601.2b), plus all additional costs and cost increases, and minus
//! all cost reductions."
//!
//! An alternative the player can't pay is not offered (see [CR 118.3]): "A player can't pay a
//! cost without having the necessary resources to pay it fully." For blight that is the rule
//! of [CR 701.68b]: "If a player is given the choice to blight but is unable to put N -1/-1
//! counters on a creature they control (usually because they control no creatures), they can't
//! choose to blight." Where only one alternative can be paid, it is chosen without asking.
//!
//! The choice is kept in the casting ([`Casting::cost_choice`]) while the cost is paid, and
//! each alternative has at most one part (the card table refuses others), which is paid as
//! the choice's own part would be. A game whose cards have no choice of costs never comes here
//! ([`Capability::CostChoices`]).
//!
//! [CR 601.2b]: https://yawgatog.com/resources/magic-rules/#R6012b
//! [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
//! [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
//! [CR 701.68b]: https://yawgatog.com/resources/magic-rules/#R70168b

use crate::card::{Cost, CostAction, CostPart, Face, ManaCost, Prompt, Purpose, Words};
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::game::life;
use crate::ids::Seat;
use crate::layout::{Layout, Number as _, Queue};
use crate::replacement::event::Sink;
use crate::state::{CastStep, Casting, Pending, StackEntry, StackItem, State};
use crate::table::{Capability, GameTable};
use vellum_kernel::UnsignedNumber as _;

use super::costs::{Payability, total_cost};
use super::steps::top;

/// The alternatives of the first choice of costs among `parts`, or none.
pub(super) fn among(parts: &'static [CostPart]) -> &'static [Cost] {
    parts
        .iter()
        .map(CostPart::alternatives)
        .find(|alternatives| !alternatives.is_empty())
        .unwrap_or(&[])
}

/// The alternatives of the choice of costs of the spell or ability `entry`: a spell's in its
/// additional cost, an ability's in its cost. None for a cost without one.
#[allow(clippy::disallowed_methods, reason = "the face being cast")]
pub(super) fn of_entry<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> &'static [Cost] {
    match entry.item {
        StackItem::Spell { card, face, .. } => among(t.def(card).face(face).additional_cost),
        StackItem::Activated { .. } | StackItem::Triggered { .. } => entry
            .ability_in(t)
            .map_or(&[], |ability| among(ability.cost().parts())),
    }
}

/// The alternatives of the choice of costs of the spell or ability being cast, on top of the
/// stack, as its [`Purpose::CostChoice`] question offers them by index; none without one.
pub fn cost_alternatives<L: Layout>(s: &State<L>, t: &GameTable) -> &'static [Cost] {
    s.stack().last().map_or(&[], |entry| of_entry(t, entry))
}

/// The part paid for `part` by the casting `c`: the chosen alternative's own part where `part`
/// is a choice of costs, or `None` where that alternative is mana alone, which the total
/// cost has; `part` itself otherwise.
#[inline]
pub(super) fn paid_part<L: Layout>(
    part: &'static CostPart,
    c: &Casting<L>,
) -> Option<&'static CostPart> {
    let CostPart::OneOf(alternatives) = part else {
        return Some(part);
    };
    let chosen = c
        .cost_choice()
        .expect("a choice of costs is chosen before it is paid");
    alternatives[usize::from(chosen)].parts().first()
}

/// `cost` with the mana of the alternative the casting `c` chose added, as an additional cost
/// is (see CR 601.2f), where the spell's face has a choice of costs.
#[cold]
#[inline(never)]
pub(super) fn with_spell_choice<L: Layout>(
    face: &Face,
    c: &Casting<L>,
    cost: ManaCost<u64>,
) -> ManaCost<u64> {
    match c.cost_choice() {
        Some(chosen) => plus(cost, among(face.additional_cost)[usize::from(chosen)].mana),
        None => cost,
    }
}

/// The mana of the alternative the casting `c` chose, added to an ability's printed `cost`.
#[cold]
#[inline(never)]
pub(super) fn with_ability_choice<L: Layout>(
    cost: &Cost,
    c: &Casting<L>,
    printed: ManaCost,
) -> ManaCost {
    match c.cost_choice() {
        Some(chosen) => printed.plus(among(cost.parts())[usize::from(chosen)].mana),
        None => printed,
    }
}

fn plus(base: ManaCost<u64>, mana: ManaCost) -> ManaCost<u64> {
    base.map_generic(|_| 0u8)
        .plus(mana)
        .map_generic(|generic| base.generic.saturating_add(u64::from(generic)))
}

/// Whether `player` has what it takes to pay the parts of the alternative `cost`, of the
/// spell or ability of the object in `itself`, read through `words`. Its mana is asked
/// with the rest of the total cost.
pub(crate) fn parts_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    itself: L::Slot,
    cost: &Cost,
    words: Words,
) -> bool {
    cost.parts().iter().all(|part| match part {
        CostPart::Chosen(action, chosen) => {
            super::parts::payable_through(s, t, player, itself, *action, chosen, words)
        }
        CostPart::Life(n) => life::can_pay(s, t, player, *n),
        CostPart::PayCounters(kind, _) => {
            super::parts::counter_parts_fit(s, t, player, *kind, || cost.parts().iter())
        }
        // See CR 118.3: "a permanent that's already tapped can't be tapped to pay a cost".
        CostPart::This(CostAction::Tap) => s
            .permanent_at(itself)
            .is_some_and(|_| !s.object(itself).is_tapped()),
        CostPart::This(CostAction::RemoveCounter(kind)) => {
            s.counters_of(itself, *kind).to_i64() >= 1
        }
        CostPart::This(CostAction::RemoveCounters(kind, n)) => {
            s.counters_of(itself, *kind).to_i64() >= i64::from(*n)
        }
        CostPart::This(_) => true,
        CostPart::Loyalty(_)
        | CostPart::OneOf(_)
        | CostPart::DiscardHand
        | CostPart::Materials(_) => {
            unreachable!("the card table refuses an alternative the engine cannot pay")
        }
    })
}

/// `base`, a spell's cost before its choice of costs is made, with the least mana among the
/// alternatives whose parts `player` can pay, as the question of whether the spell can be
/// cast at all reads it; `base` where the face has no choice of costs. Where no alternative's
/// parts can be paid, the spell can't be cast, and the most mana any alternative asks stands
/// in, as it would for one with all of them.
#[inline]
pub(super) fn least_spell_cost<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    base: ManaCost<u64>,
) -> ManaCost<u64> {
    if !t.can(Capability::CostChoices) || face.additional_cost.is_empty() {
        return base;
    }
    least_cost(s, t, player, slot, among(face.additional_cost), base)
}

#[cold]
#[inline(never)]
fn least_cost<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    alternatives: &'static [Cost],
    base: ManaCost<u64>,
) -> ManaCost<u64> {
    if alternatives.is_empty() {
        return base;
    }
    let words = s.words_of(slot);
    let mana = alternatives
        .iter()
        .filter(|cost| parts_payable(s, t, player, slot, cost, words))
        .map(|cost| cost.mana)
        .min_by_key(|mana| mana.mana_value())
        .unwrap_or(ManaCost::generic(u8::MAX));
    plus(base, mana)
}

/// The least mana among the alternatives of the choice of costs of `ability`, as for a spell
/// ([`least_spell_cost`]), added to its printed mana `cost`.
#[cold]
#[inline(never)]
pub(super) fn least_ability_cost<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    ability: &crate::card::Ability,
    cost: ManaCost,
) -> ManaCost {
    let alternatives = among(ability.cost().parts());
    let words = s.words_of(slot);
    alternatives
        .iter()
        .filter(|alternative| parts_payable(s, t, player, slot, alternative, words))
        .map(|alternative| alternative.mana)
        .min_by_key(|mana| mana.mana_value())
        .map_or(ManaCost::generic(u8::MAX), |mana| cost.plus(mana))
}

/// Whether the spell or ability being cast by `c` still has its choice of costs to make.
#[inline]
pub(super) fn pending<L: Layout>(s: &State<L>, t: &GameTable, c: &Casting<L>) -> bool {
    t.can(Capability::CostChoices) && c.cost_choice().is_none() && !of_entry(t, top(s)).is_empty()
}

/// Makes the choice of costs where it has one answer, and otherwise asks it
/// ([`CastStep::CostChoice`]). The caller goes on to the total cost once it is made.
#[cold]
#[inline(never)]
pub(super) fn settle<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    c: &mut Casting<L>,
) -> Result<bool, Full> {
    let options = options(s, t, c)?;
    if let [Opt::Number(only)] = options.as_slice() {
        c.choose_cost(only.to_u8_saturating());
        return Ok(true);
    }
    c.step = CastStep::CostChoice;
    s.ask(Pending::Casting(*c));
    Ok(false)
}

/// The answers to [`CastStep::CostChoice`]: the index of each alternative whose parts the
/// player can pay and whose mana, with the rest of the total cost, they can pay too.
fn options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let entry = top(s);
    let alternatives = of_entry(t, entry);
    let itself = entry
        .object()
        .expect("a spell's card or an ability's source")
        .slot;
    let words = s.entry_words(entry);
    let payability = Payability::of(s, t, entry);
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for (index, cost) in (0u8..).zip(alternatives) {
        if !parts_payable(s, t, c.player, itself, cost, words) {
            continue;
        }
        let mut chosen = *c;
        chosen.choose_cost(index);
        let total = total_cost(s, t, entry, &chosen)?;
        if payability.covers(s, t, &chosen, entry, total)? {
            out.push(Opt::Number(L::Count::from(index)))?;
        }
    }
    if out.is_empty() {
        // The cast was offered as payable, so some answer pays: the checks disagree only
        // where one of them is wrong, and the first alternative is then as good as any.
        out.push(Opt::Number(L::Count::from(0)))?;
    }
    Ok(out)
}

/// The question of [`CastStep::CostChoice`]: which alternative to pay, each an option by its
/// index, as Arena's choice between the costs of a spell such as "blight 2 or pay {1}".
#[cold]
#[inline(never)]
pub(super) fn decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<Decision<L>, Full> {
    let alternatives = of_entry(t, top(s));
    let prompt = Prompt::new(Purpose::CostChoice)
        .most(u16::try_from(alternatives.len()).unwrap_or(u16::MAX));
    Ok(Decision::options(
        c.player,
        DecisionKind::Mode,
        options(s, t, c)?,
        prompt,
    ))
}

/// Applies the answer to [`CastStep::CostChoice`] and goes on to pay the total cost.
#[cold]
#[inline(never)]
pub(super) fn perform<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
    option: Option<Opt<L>>,
) -> Result<(), Full> {
    let Some(Opt::Number(index)) = option else {
        unreachable!("an alternative's index");
    };
    c.choose_cost(index.to_u8_saturating());
    super::steps::begin_payment(s, t, sink, c)
}
