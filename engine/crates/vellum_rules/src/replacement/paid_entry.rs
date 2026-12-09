//! A permanent that enters only if its controller pays a cost ([`Rewrite::EntersUnless`]):
//! "If this artifact would enter, you may discard a land card instead. If you do, put this
//! artifact onto the battlefield. If you don't, put it into its owner's graveyard."
//!
//! The replacement is the permanent's own and modifies how it enters, so its choice is made
//! before it enters, as every such choice is (see [CR 614.12a]): "If a replacement effect that
//! modifies how a permanent enters the battlefield requires a choice, that choice is made
//! before the permanent enters the battlefield." It is asked once the move's other
//! replacements have applied ([`paying_to_enter`]), and the cost is paid at once, before any
//! object of the batch moves. A permanent whose cost is not paid is put into its owner's
//! graveyard instead, a move that meets its own replacement effects, and it never enters, so
//! nothing sees it enter (see [CR 614.6]): "If an event is replaced, it never happens."
//!
//! A land that is played asks before the move instead (`casting::land`), where its
//! controller pays or declines in [`crate::state::Pending::EnterPaying`].
//!
//! Implements: none. Asks for and pays the cost of a replacement of the parent module's kind.
//!
//! [CR 614.12a]: https://yawgatog.com/resources/magic-rules/#R61412a
//! [CR 614.6]: https://yawgatog.com/resources/magic-rules/#R6146

use vellum_kernel::query::Copiable;

use super::{Move, answer, entering_values, selected_copy};
use crate::bitboard::Bitboard;
use crate::card::{
    AbilityIx, Chosen, CostAction, CostPart, Measure, Part, Prompt, Replaced, Rewrite,
};
use crate::casting::parts;
use crate::continuous::layers;
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt, collapse};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Entry, Sink};
use crate::state::{AbilityMask, State, Zone};
use crate::table::GameTable;

/// The cost an "enters only if paid" replacement of the object in `slot` asks as it enters
/// as `entry` says, as a copy of `copied` if it chose one, with whether paying is optional.
/// `None` when it has none, or would not keep it on the battlefield
/// ([`layers::lost_entering`]).
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face the permanent enters with (see CR 614.12)"
)]
pub(crate) fn cost_to_enter<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    entry: Entry<L>,
    copied: Option<Copiable<L>>,
) -> Result<Option<(&'static CostPart, bool)>, Full> {
    let face = entering_values(s, t, slot, entry, copied).face(t);
    let Some((n, cost, may, ability)) = (0u8..).zip(face.abilities).find_map(|(n, a)| {
        let r = a.replacement()?;
        match (r.replaces, r.rewrite) {
            (Replaced::ThisEnters, Rewrite::EntersUnless { cost, may }) => Some((n, cost, may, a)),
            _ => None,
        }
    }) else {
        return Ok(None);
    };
    let lost = layers::lost_entering(s, t, slot, entry, face, copied)?;
    let paid = !lost.contains(AbilityIx::new(n));
    if paid {
        crate::coverage::hit(ability);
    }
    Ok(paid.then_some((cost, may)))
}

/// The objects the cost to enter of the permanent spell in `slot` takes, for naming them in
/// the question that asks it ("Discard a land card?"). `None` when it has no such cost.
#[must_use]
pub fn entering_cost<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<(CostAction, &'static Chosen)> {
    let (cost, _) = cost_to_enter(s, t, slot, Entry::default(), None).ok()??;
    cost.paid_to_enter()
}

/// The action and the objects of `cost`, which the card table accepted as one paid as a
/// permanent enters, and how many objects pay it.
fn parts_of(cost: &CostPart) -> (CostAction, &Chosen, u8) {
    let Some((action, chosen)) = cost.paid_to_enter() else {
        unreachable!("the card table refuses any other cost to enter")
    };
    let Measure::Count(n) = chosen.measure else {
        unreachable!("a cost to enter pays with a number of objects")
    };
    (action, chosen, n)
}

/// The objects `player` may pay `cost` with for the object in `slot`, or `None` when there
/// are too few to pay it all (see CR 118.3: "A player can't pay a cost without having the
/// necessary resources to pay it fully.").
pub(crate) fn payable_with<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    cost: &CostPart,
) -> Option<Bitboard<L::Slot>> {
    let (action, chosen, n) = parts_of(cost);
    let able = parts::candidates(s, t, player, slot, action, chosen);
    (able.count() >= u32::from(n)).then_some(able)
}

/// Whether to pay a cost to enter, before its picks: a yes or no about the objects `able`
/// that a yes picks among.
pub(crate) fn whether<L: Layout>(
    player: Seat,
    cost: &CostPart,
    able: Bitboard<L::Slot>,
) -> Result<Decision<L>, Full> {
    let (action, chosen, n) = parts_of(cost);
    let mut list = <L::Queue<Opt<L>, OPTIONS>>::default();
    list.push(Opt::Yes)?;
    list.push(Opt::No)?;
    let prompt = Prompt::new(parts::purpose(action, chosen))
        .most(u16::from(n))
        .part(Part::Whether);
    Ok(Decision::options(player, DecisionKind::YesNo, list, prompt).about(able))
}

/// One pick of the objects that pay a cost to enter, among `able` less those `picked`.
pub(crate) fn pick<L: Layout>(
    s: &State<L>,
    player: Seat,
    cost: &CostPart,
    able: Bitboard<L::Slot>,
    picked: Bitboard<L::Slot>,
) -> Decision<L> {
    let (action, chosen, n) = parts_of(cost);
    let left = u32::from(n).saturating_sub(picked.count());
    let prompt = Prompt::new(parts::purpose(action, chosen)).most(u16::try_from(left).unwrap_or(1));
    Decision::objects(
        player,
        DecisionKind::ChooseObject,
        collapse(s, able & !picked),
        prompt,
    )
}

/// Whether `picked` is enough to pay `cost`.
pub(crate) fn enough<L: Layout>(cost: &CostPart, picked: Bitboard<L::Slot>) -> bool {
    picked.count() >= u32::from(parts_of(cost).2)
}

/// `player` pays `cost` with `objects` for the permanent in `slot`. The batch of moves under
/// way keeps what its permanents chose until they move, so the payment's own moves, a batch
/// of their own, find none of it. The cost is paid to the permanent's own replacement
/// effect, which is what the events of the payment name as their cause.
pub(crate) fn pay<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    player: Seat,
    cost: &CostPart,
    objects: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let (action, chosen, _) = parts_of(cost);
    let values = std::mem::take(&mut sink.chosen);
    let copies = std::mem::take(&mut sink.copies);
    let taker = sink.taker.take();
    sink.enter_source(|| s.object_ref(slot));
    let paid = parts::pay_with_all(s, t, sink, action, chosen, player, objects);
    sink.leave();
    sink.chosen = values;
    sink.copies = copies;
    sink.taker = taker;
    paid
}

/// Applies an "enters only if paid" replacement to `m`, a move onto the battlefield whose
/// other replacements have applied: its controller pays the cost, or the move becomes one to
/// its owner's graveyard. A land being played has paid already (`entry.cost_paid`). The questions
/// are asked through the record of answers ([`answer`]): an optional cost's yes or no, then
/// one pick for each object it takes. A cost that cannot be paid asks nothing. `None` when
/// the object, not paid for, stays where it is: in its owner's graveyard already. Out of
/// line: only a game with a card that chooses as it enters comes here.
#[cold]
#[inline(never)]
pub(crate) fn paying_to_enter<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    m: Move<L>,
) -> Result<Option<Move<L>>, Full> {
    let copied = selected_copy(sink, m.slot);
    let Some((cost, may)) = cost_to_enter(s, t, m.slot, m.entry, copied)? else {
        return Ok(Some(m));
    };
    let player = super::entering_player(s, m.slot, m.entry.controller);
    if let Some(able) = payable_with(s, t, player, m.slot, cost) {
        let yes = !may || {
            let d = whether(player, cost, able)?;
            d.candidates.option(answer(s, sink, &d)?) == Some(Opt::Yes)
        };
        if yes {
            let mut picked = Bitboard::EMPTY;
            while !enough::<L>(cost, picked) {
                let d = pick(s, player, cost, able, picked);
                let c = answer(s, sink, &d)?;
                picked.insert(d.candidates.object(c).expect("an object picked"));
            }
            pay(s, t, sink, m.slot, player, cost, picked)?;
            return Ok(Some(m));
        }
    }
    declined(s, t, sink, m)
}

/// The move of a permanent whose cost to enter was not paid: to its owner's graveyard
/// instead, with that move's own replacements applied, or none for a card in that graveyard
/// already. What it chose as it would have entered is forgotten.
fn declined<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    m: Move<L>,
) -> Result<Option<Move<L>>, Full> {
    sink.chosen.retain(|&(p, _)| p != m.slot);
    sink.copies.retain(|&(p, _)| p != m.slot);
    if m.from == Zone::Graveyard {
        return Ok(None);
    }
    let instead = Move {
        to: Zone::Graveyard,
        entry: Entry::default(),
        ..m
    };
    super::moving(s, t, sink, instead).map(Some)
}
