//! Emerge (CR 702.119): the permanent a spell's emerge cost sacrifices is chosen before the
//! total cost is found, its mana value reduces that cost, its mana abilities may still pay
//! the cost, and it is sacrificed with the rest of the cost once the mana is paid.
//!
//! Implements: CR 702.119
//!
//! Per [CR 702.119a], "Emerge represents two static abilities that function while the spell with
//! emerge is on the stack. 'Emerge [cost]' means 'You may cast this spell by paying [cost]
//! and sacrificing a creature rather than paying its mana cost' and 'If you chose to pay this
//! spell's emerge cost, its total cost is reduced by an amount of generic mana equal to the
//! sacrificed creature's mana value.'" Per [CR 702.119b], "'Emerge from [quality] [cost]' means
//! 'You may cast this spell by paying [cost] and sacrificing a [quality] permanent rather than
//! paying its mana cost'".
//!
//! Per [CR 702.119c], "You choose which permanent to sacrifice as you choose to pay a spell's
//! emerge cost (see rule 601.2b), and you sacrifice that permanent as you pay the total cost
//! (see rule 601.2h)." So the steps follow the casting rules' order: the permanent is chosen
//! ([`CastStep::Emerge`]) and remembered on it ([`Memo::EmergeWith`]), its mana value
//! reduces the total cost (see CR 601.2f), mana abilities are activated (see CR 601.2g),
//! which may tap the chosen permanent, and it is sacrificed as the cost is paid (see
//! CR 601.2h, [`sacrifice`]).
//!
//! [CR 702.119a]: https://yawgatog.com/resources/magic-rules/#R702119a
//! [CR 702.119b]: https://yawgatog.com/resources/magic-rules/#R702119b
//! [CR 702.119c]: https://yawgatog.com/resources/magic-rules/#R702119c

use crate::bitboard::Bitboard;
use crate::card::{
    AbilityKind, CastingOption, Castings, Chosen, CostAction, CostPart, Face, ManaCost, Prompt,
    Purpose,
};
use crate::decision::{Candidates, Decision, DecisionKind, Opt, Refusal};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Number as _};
use crate::replacement::event::Sink;
use crate::state::{CastKind, CastStep, Casting, Memo, Pending, StackEntry, StackItem, State};
use crate::table::GameTable;
use vellum_kernel::memos::Link;

use super::costs::{Payability, total_cost};
use super::parts;
use super::steps::top;

/// The part an emerge cost among `costs` sacrifices with: one permanent its filter accepts,
/// a creature or, for "emerge from [quality]", one of that quality. None without emerge.
pub(super) fn sacrificed(face: &Face, costs: Castings) -> Option<&'static Chosen> {
    if costs.is_empty() {
        return None;
    }
    costs.paid(face).find_map(|option| {
        let CastingOption::Emerge { parts, .. } = option else {
            return None;
        };
        parts.iter().find_map(|part| {
            let CostPart::Chosen(CostAction::Sacrifice, chosen) = part else {
                return None;
            };
            Some(chosen)
        })
    })
}

/// The emerge part of the spell `entry`, if it is a spell cast for its emerge cost.
#[allow(clippy::disallowed_methods, reason = "the face being cast")]
fn of_entry<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> Option<&'static Chosen> {
    match entry.item {
        StackItem::Spell {
            card, face, costs, ..
        } => sacrificed(t.def(card).face(face), costs),
        StackItem::Activated { .. } | StackItem::Triggered { .. } => None,
    }
}

/// `cost` reduced by the mana value `by` of the permanent chosen for the emerge cost, in its
/// generic mana alone and never below {0} ([CR 601.2f]): "If the mana component of the total
/// cost is reduced to nothing by cost reduction effects, it is considered to be {0}. It can't
/// be reduced to less than {0}."
///
/// [CR 601.2f]: https://yawgatog.com/resources/magic-rules/#R6012f
#[inline]
pub(super) fn reduce(cost: ManaCost<u64>, by: u64) -> ManaCost<u64> {
    ManaCost {
        generic: cost.generic.saturating_sub(by),
        ..cost
    }
}

/// Whether a mana ability of the permanent in `slot` would move it as its cost: a Treasure's
/// or Lotus Petal's sacrifice. Such an ability may not pay for the spell that permanent is
/// chosen to emerge, since the permanent must still be there to be sacrificed (CR 601.2h).
/// The permanent's other mana abilities may, so a permanent with both kinds is not spent at
/// all, which keeps the payment legal at the price of a payment no card yet needs.
fn moves_itself<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    s.abilities(t, slot).any(|(_, a)| {
        a.kind() == AbilityKind::Mana
            && a.cost().parts().iter().any(|part| {
                matches!(
                    part,
                    CostPart::This(
                        CostAction::Sacrifice | CostAction::ReturnToHand | CostAction::Exile
                    )
                )
            })
    })
}

/// The permanent `slot` as something the mana payment may not spend: itself if a mana
/// ability of it would move it ([`moves_itself`]), else nothing.
fn kept_slot<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Bitboard<L::Slot> {
    if moves_itself(s, t, slot) {
        Bitboard::single(slot)
    } else {
        Bitboard::EMPTY
    }
}

/// What the payment of the spell `entry` may not spend because it is chosen for the spell's
/// emerge cost ([`kept_slot`]). Read only in a game where a spell's cost can move a permanent.
#[cold]
#[inline(never)]
pub(super) fn kept<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
) -> Bitboard<L::Slot> {
    let Some(spell) = entry.spell() else {
        return Bitboard::EMPTY;
    };
    match s.chosen_to_emerge(spell) {
        Some(slot) => kept_slot(s, t, slot),
        None => Bitboard::EMPTY,
    }
}

/// The permanents `player` controls that the emerge part `chosen` of the card in `slot`
/// accepts.
fn candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    chosen: &Chosen,
) -> Bitboard<L::Slot> {
    parts::candidates(s, t, player, slot, CostAction::Sacrifice, chosen)
}

/// Why `player` can't cast the card in `slot` for its emerge cost, if they can't: no
/// permanent the emerge part `chosen` accepts leaves the rest of the cost payable. `tries`
/// says why the cost is refused with a reduction of the given mana value, never spending the
/// given permanents. A candidate's own mana counts, as it may tap for mana before it is
/// sacrificed (see CR 601.2g).
#[cold]
#[inline(never)]
pub(super) fn refusal<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    chosen: &Chosen,
    tries: impl Fn(u64, Bitboard<L::Slot>) -> Option<Refusal<L>>,
) -> Option<Refusal<L>> {
    let mut refused = Refusal::Cost;
    for candidate in candidates(s, t, player, slot, chosen).sorted(|slot| slot) {
        // A candidate whose reduction pays leaves nothing refused.
        refused = tries(s.mana_value(t, candidate), kept_slot(s, t, candidate))?;
    }
    Some(refused)
}

/// Whether the casting `c` turns to choosing the permanent for its spell's emerge cost: it
/// is a spell cast for that cost, and none is chosen yet.
#[cold]
#[inline(never)]
pub(super) fn asks<L: Layout>(s: &State<L>, t: &GameTable, c: &Casting<L>) -> bool {
    let entry = top(s);
    matches!(c.kind, CastKind::Spell { .. })
        && of_entry(t, entry).is_some()
        && entry
            .spell()
            .is_some_and(|spell| s.chosen_to_emerge(spell).is_none())
}

/// The casting `c` with the reduction the permanent in `slot` gives its spell.
fn reduced_by<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    slot: L::Slot,
) -> Result<Casting<L>, Full> {
    let mut reduced = *c;
    reduced.activation_reduction =
        L::Mana::try_from_u64(s.mana_value(t, slot)).ok_or(Full::here())?;
    Ok(reduced)
}

/// The permanents that may be chosen for the emerge cost: those the part accepts whose
/// reduction leaves the rest of the cost payable, so the casting can always be completed.
fn choices<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<Bitboard<L::Slot>, Full> {
    let entry = top(s);
    let chosen = of_entry(t, entry).expect("a spell cast for its emerge cost");
    let spell = entry.spell().expect("a spell").slot;
    let mut able = Bitboard::EMPTY;
    for candidate in candidates(s, t, c.player, spell, chosen).sorted(|slot| slot) {
        let reduced = reduced_by(s, t, c, candidate)?;
        let cost = total_cost(s, t, entry, &reduced)?;
        let payability = Payability::of(s, t, entry).excluding(kept_slot(s, t, candidate));
        if payability.covers(s, t, &reduced, entry, cost)? {
            able.insert(candidate);
        }
    }
    Ok(able)
}

/// The question of [`CastStep::Emerge`]: Arena's "Select an artifact to sacrifice.", asked
/// right after the way to cast is chosen and before any payment.
pub(super) fn decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<Decision<L>, Full> {
    Ok(Decision {
        player: c.player,
        decider: c.player,
        kind: DecisionKind::ChooseObject,
        candidates: Candidates::Objects(choices(s, t, c)?),
        prompt: Prompt::new(Purpose::Sacrifice).most(1),
        about: Bitboard::EMPTY,
        filter: None,
    })
}

/// Asks for the permanent to sacrifice for the emerge cost ([`CastStep::Emerge`]).
#[cold]
#[inline(never)]
pub(super) fn ask<L: Layout>(s: &mut State<L>, mut c: Casting<L>) {
    c.step = CastStep::Emerge;
    s.ask(Pending::Casting(c));
}

/// Chooses the permanent answered for the emerge cost: it remembers the spell, and its mana
/// value becomes the spell's cost reduction. Nothing moves yet.
#[cold]
#[inline(never)]
pub(super) fn choose<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    c: &mut Casting<L>,
    option: Option<Opt<L>>,
    object: Option<L::Slot>,
) -> Result<(), Full> {
    let ((Some(Opt::Object(slot)), _) | (_, Some(slot))) = (option, object) else {
        unreachable!("a permanent to sacrifice for the emerge cost");
    };
    let spell = top(s).spell().expect("a spell cast for its emerge cost");
    *c = reduced_by(s, t, c, slot)?;
    s.remember(slot, Memo::EmergeWith(Link::to(spell)))
}

/// Sacrifices the permanent chosen for the emerge cost of the spell being cast, as the total
/// cost is paid once its mana is (see CR 601.2h). A spell cast any other way pays nothing
/// here. The chosen permanent cannot leave before then: no mana ability that would move it
/// pays for the spell ([`kept`]), and nothing else happens while a spell is cast.
#[cold]
#[inline(never)]
pub(super) fn sacrifice<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    c: &Casting<L>,
) -> Result<(), Full> {
    let entry = top(s);
    let Some(chosen) = of_entry(t, entry) else {
        return Ok(());
    };
    let Some(slot) = entry.spell().and_then(|spell| s.chosen_to_emerge(spell)) else {
        debug_assert!(false, "the permanent chosen for the emerge cost left");
        return Ok(());
    };
    parts::pay_with_all(
        s,
        t,
        sink,
        CostAction::Sacrifice,
        chosen,
        c.player,
        Bitboard::single(slot),
    )
}
