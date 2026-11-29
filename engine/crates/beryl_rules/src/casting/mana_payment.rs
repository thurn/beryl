//! Chooses mana payments for spells and abilities and preserves the resources for their other costs.
//!
//! Implements: none. Checks the complete payment required by the enclosing casting module.

use crate::bitboard::Bitboard;
use crate::card::{Castings, CostAction, CostPart, Face, FaceIx, ManaCost, Prompt, Purpose};
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::mana::{self, Paying, Plans};
use crate::replacement::event::Sink;
use crate::state::{CastStep, Casting, StackEntry, StackItem, State};
use crate::table::{Capability, GameTable};

use super::activation_payment::{self, ActivationPayment};
use super::costs::{spent_by_entry, total_cost};
use super::parts;
use super::steps::{advance, after_mana, top};

/// A spell whose other costs can use one of the permanents that pays its mana.
/// See [CR 601.2g], "Mana abilities must be activated before costs are paid," and
/// [CR 601.2h], "Partial payments are not allowed."
///
/// [CR 601.2g]: https://yawgatog.com/resources/magic-rules/#R6012g
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
pub(super) struct SacrificeCost<L: Layout> {
    player: Seat,
    slot: L::Slot,
    face: &'static Face,
    costs: Castings,
}

impl<L: Layout> SacrificeCost<L> {
    fn of(player: Seat, slot: L::Slot, face: &'static Face, costs: Castings) -> Option<Self> {
        if face.additional_cost.is_empty() && costs.is_empty() {
            return None;
        }
        face.cost_parts(costs)
            .any(|part| matches!(part, CostPart::Chosen(CostAction::Sacrifice, _)))
            .then_some(Self {
                player,
                slot,
                face,
                costs,
            })
    }

    #[inline]
    #[allow(
        clippy::disallowed_methods,
        reason = "reads the face of the spell being paid for"
    )]
    pub(super) fn of_entry(t: &GameTable, entry: &StackEntry<L>) -> Option<Self> {
        if !t.can(Capability::SacrificeToCast) {
            return None;
        }
        let StackItem::Spell {
            card, face, costs, ..
        } = entry.item
        else {
            return None;
        };
        Self::of(
            entry.controller(),
            entry.spell()?.slot,
            t.def(card).face(face),
            costs,
        )
    }

    pub(super) fn payable(
        &self,
        s: &State<L>,
        t: &GameTable,
        mana: ManaCost<L::Mana>,
        paying: Paying<L>,
    ) -> Result<bool, Full> {
        if !self.rest_is_payable(s, t)? {
            return Ok(false);
        }
        if mana.is_zero() {
            return Ok(true);
        }
        if !self
            .plans(s, t, &mut Sink::off(), mana, true, paying)?
            .is_empty()
        {
            return Ok(true);
        }
        // No plan pays it now, but activating outlets first might: try each first step.
        if super::outlets::offered(s, t, self.player) {
            let keeps = |after: &State<L>, cost| self.payable(after, t, cost, paying);
            return super::outlets::payable_through(
                s,
                t,
                self.player,
                mana,
                Bitboard::EMPTY,
                paying,
                &keeps,
            );
        }
        Ok(false)
    }

    fn rest_is_payable(&self, s: &State<L>, t: &GameTable) -> Result<bool, Full> {
        parts::spell_payable(s, t, self.player, self.slot, self.face, self.costs)
    }

    fn plans(
        &self,
        s: &State<L>,
        t: &GameTable,
        sink: &mut Sink<L>,
        cost: ManaCost<L::Mana>,
        greedy: bool,
        paying: Paying<L>,
    ) -> Result<Plans<L>, Full> {
        mana::plans_accepting::<L, true, false>(
            s,
            t,
            sink,
            self.player,
            cost,
            Bitboard::EMPTY,
            greedy,
            paying,
            |plan| {
                let mut after = s.clone();
                crate::coverage::without_recording(|| {
                    let mut sink = Sink::off();
                    mana::pay(
                        &mut after,
                        t,
                        &mut sink,
                        self.player,
                        cost,
                        Bitboard::EMPTY,
                        plan,
                        paying,
                    )?;
                    crate::continuous::layers::refresh(&mut after, t, &mut sink)
                })?;
                self.rest_is_payable(&after, t)
            },
        )
    }
}

/// Checks the full cost in a game that can ask for a sacrifice when casting.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn whole_cost_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face_index: FaceIx,
    face: &'static Face,
    costs: Castings,
    mana: ManaCost<L::Mana>,
) -> Result<bool, Full> {
    match SacrificeCost::of(player, slot, face, costs) {
        Some(other) => other.payable(s, t, mana, Paying::casting(s, t, slot, face_index)),
        None => parts::spell_payable(s, t, player, slot, face, costs),
    }
}

/// Finds plans that leave the other costs payable. A plan excludes a source the cost
/// itself taps or sacrifices ([`spent_by_entry`]). On success, `cost` is set to the
/// requirement the payment matcher used for these plans.
#[inline]
pub(super) fn plans<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
    cost: &mut ManaCost<L::Mana>,
    greedy: bool,
) -> Result<Plans<L>, Full> {
    if let Some(payment) = ActivationPayment::of_entry(t, entry, *cost) {
        return payment.plans(s, t, sink, cost, greedy);
    }
    let paying = Paying::entry(s, t, entry);
    match SacrificeCost::of_entry(t, entry) {
        Some(other) => other.plans(s, t, sink, *cost, greedy, paying),
        None => mana::plans(
            s,
            t,
            sink,
            entry.controller(),
            *cost,
            spent_by_entry(t, entry),
            greedy,
            paying,
        ),
    }
}

/// Offers the next choices of a manual mana payment.
pub(super) fn manual_decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    remaining: ManaCost<L::Mana>,
) -> Result<Decision<L>, Full> {
    let entry = top(s);
    let list = if activation_payment::has_rule(t) {
        let printed = total_cost(s, t, entry, c)?;
        if let Some(payment) = ActivationPayment::of_entry(t, entry, printed) {
            payment.manual_options(s, t, printed, remaining)?
        } else {
            options(s, t, entry, remaining)?
        }
    } else {
        options(s, t, entry, remaining)?
    };
    let prompt = Prompt::new(Purpose::Mana)
        .cost(remaining.map_generic(beryl_kernel::UnsignedNumber::to_u8_saturating));
    Ok(Decision::options(
        c.player,
        DecisionKind::ManaPayment,
        list,
        prompt,
    ))
}

/// Applies one answer to a manual mana payment.
pub(super) fn perform_manual<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
    remaining: ManaCost<L::Mana>,
    option: Opt<L>,
) -> Result<(), Full> {
    if let Opt::Activate { slot, ability } = option
        && super::outlets::is_outlet(s, t, slot, ability)
    {
        return super::outlets::begin_outlet(s, t, sink, c, slot, ability, Some(remaining), false);
    }
    let entry = top(s);
    let paying = Paying::entry(s, t, entry);
    let mut matched = remaining;
    if activation_payment::has_rule(t) {
        let printed = total_cost(s, t, entry, &c)?;
        if let Some(payment) = ActivationPayment::of_entry(t, entry, printed) {
            if !matches!(option, Opt::Pool(_)) {
                mana::manual_float(s, t, sink, c.player, option)?;
                return advance(s, t, sink, c);
            }
            matched = payment.manual_cost(s, t, printed, remaining)?;
        }
    }
    let (remaining, color) = mana::manual_pay(s, t, sink, c.player, matched, option, paying)?;
    if let Some(color) = color {
        super::spent::record_one(s, t, &c, color)?;
    }
    if remaining.is_zero() {
        return after_mana(s, t, sink, c);
    }
    c.step = CastStep::Manual { remaining };
    advance(s, t, sink, c)
}

/// A manual payment may activate a mana ability only if the rest can still be paid.
pub(super) fn options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    remaining: ManaCost<L::Mana>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let player = entry.controller();
    let paying = Paying::entry(s, t, entry);
    if super::outlets::offered(s, t, player) {
        return super::outlets::manual_options(s, t, player, remaining, paying);
    }
    let exclude = spent_by_entry(t, entry);
    let options = mana::manual_options(s, t, player, remaining, exclude, paying)?;
    let Some(other) = SacrificeCost::of_entry(t, entry) else {
        return Ok(options);
    };
    let mut allowed: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for &option in options.iter() {
        let mut after = s.clone();
        let rest = crate::coverage::without_recording(|| {
            let mut sink = Sink::off();
            let rest =
                mana::manual_pay(&mut after, t, &mut sink, player, remaining, option, paying)?.0;
            crate::continuous::layers::refresh(&mut after, t, &mut sink)?;
            Ok(rest)
        })?;
        if other.payable(&after, t, rest, paying)? {
            allowed.push(option)?;
        }
    }
    Ok(allowed)
}
