//! Delve ([CR 702.66a]): "For each generic mana in this spell's total cost, you may exile a
//! card from your graveyard rather than pay that mana." The part of a spell's cost that delve
//! adds, and how many cards it may take; `parts` pays it.
//!
//! Implements: CR 702.66a, CR 607.2q
//!
//! [CR 702.66a]: https://yawgatog.com/resources/magic-rules/#R70266a

use crate::bitboard::Bitboard;
use crate::card::{
    Castings, Chosen, CostAction, CostPart, Face, FaceIx, Keywords, Measure, Objects,
};
use crate::filter::Filter;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::{Seat, SlotId};
use crate::layout::Layout;
use crate::mana::{self, Funds};
use crate::objects::linked::link;
use crate::replacement::event::Sink;
use crate::state::{Casting, StackEntry, StackItem, State, Zone};
use crate::table::{Capability, GameTable};
use vellum_card::Node;
use vellum_kernel::layout::PaymentCost;
use vellum_kernel::memos::LinkKind;

use super::convoke;
use super::parts::{candidates, payable_with_substitutes};

/// What delve has its spell's caster do rather than pay generic mana
/// ([CR 702.66a]): "For each generic mana in this spell's total cost, you may exile a card
/// from your graveyard rather than pay that mana." A part of no cost printed on a card, which
/// the casting steps name by [`DELVE_PART`].
///
/// [CR 702.66a]: https://yawgatog.com/resources/magic-rules/#R70266a
pub(super) static DELVE: CostPart = CostPart::Chosen(
    CostAction::Exile,
    Chosen {
        zone: Zone::Graveyard,
        filter: Filter::Any,
        other: false,
        measure: Measure::ForGeneric(u8::MAX),
    },
);

/// The index the casting steps give [`DELVE`] among a spell's parts, past any it prints.
pub(super) const DELVE_PART: u8 = u8::MAX;

/// Whether `face`, a spell's, has delve. Delve functions only while its spell is on the
/// stack ([CR 702.66a]), where an effect that grants or removes abilities reaches no spell
/// this engine plays, so the face's keywords answer.
///
/// [CR 702.66a]: https://yawgatog.com/resources/magic-rules/#R70266a
pub(super) fn delves(face: &Face) -> bool {
    face.keywords.contains(Keywords::DELVE)
}

/// Whether `player` can pay `cost` for casting the card in `slot` as its face `face`, a spell
/// with delve, cast with the options `costs`, exiling cards from their graveyard for its
/// generic mana (CR 702.66a). The rest may be paid with restricted mana the spell accepts,
/// such as mana that may be spent only on creature spells of a chosen type
/// ([`mana::Paying`]). Delve may take only the cards the spell's other parts leave
/// ([`delve_most`]).
#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
pub(super) fn delve_pays<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    funds: &Funds<L>,
    player: Seat,
    slot: L::Slot,
    face: FaceIx,
    costs: Castings,
    cost: PaymentCost<L>,
) -> bool {
    let cards = delve_candidates(s, t, player, slot);
    let face_ref = s.copiable(slot).turned(t, face).face(t);
    let most = delve_most(face_ref, costs, cards);
    if let Some(part) = convoke::part_of(face_ref) {
        return convoke::convoke_pays(
            s,
            t,
            funds,
            player,
            slot,
            face,
            part,
            after_delving::<L>(cost, most),
        );
    }
    let paying = mana::Paying::casting(s, t, slot, face);
    payable_with_substitutes(s, t, funds, cost, most, cards, Bitboard::EMPTY, paying)
}

/// The rest of a locked-in cost after exiling up to `cards` for delve (CR 702.66a).
pub(super) fn after_delving<L: Layout>(mut cost: PaymentCost<L>, cards: u8) -> PaymentCost<L> {
    cost.generic -= cost.generic.min(L::Mana::from(cards));
    cost
}

/// Whether the spell can pay without spending mana, including a free cost. Delve can only
/// discharge generic mana (CR 702.66a). The rest may be paid by convoke or improvise.
#[cold]
#[inline(never)]
pub(super) fn pays_without_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    costs: Castings,
    mut cost: PaymentCost<L>,
) -> bool {
    if cost.is_zero() {
        return true;
    }
    if delves(face) && cost.generic != L::Mana::default() {
        let cards = delve_candidates(s, t, player, slot);
        cost = after_delving::<L>(cost, delve_most(face, costs, cards));
    }
    cost.is_zero()
        || convoke::part_of(face).is_some_and(|part| convoke::objects_pay(s, player, part, cost))
}

/// Tests the announced cost while selecting X or a Phyrexian payment.
pub(super) fn entry_pays<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    entry: &StackEntry<L>,
    face_ref: &Face,
    cost: PaymentCost<L>,
) -> Result<bool, Full> {
    let StackItem::Spell {
        object,
        face,
        costs,
        ..
    } = entry.item
    else {
        return Ok(false);
    };
    if super::parts::forbids_mana(t, entry) {
        return Ok(pays_without_mana(
            s,
            t,
            c.player,
            object.slot,
            face_ref,
            costs,
            cost,
        ));
    }
    let funds = Funds::of(s, t, c.player)?;
    Ok(delve_pays(
        s,
        t,
        &funds,
        c.player,
        object.slot,
        face,
        costs,
        cost,
    ))
}

/// Whether the cost remaining after delve is payable, with convoke if the spell has it.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::disallowed_methods, reason = "reads the face being cast")]
pub(super) fn after_delve_pays<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    funds: Option<&Funds<L>>,
    cost: PaymentCost<L>,
) -> bool {
    if cost.is_zero() {
        return true;
    }
    let StackItem::Spell {
        object, card, face, ..
    } = entry.item
    else {
        unreachable!("delve is a spell ability");
    };
    let player = entry.controller();
    if let Some(part) = convoke::part_of(t.def(card).face(face)) {
        return match funds {
            Some(funds) => {
                convoke::convoke_pays(s, t, funds, player, object.slot, face, part, cost)
            }
            None => convoke::objects_pay(s, player, part, cost),
        };
    }
    funds.is_some_and(|funds| {
        funds.pays_for(
            s,
            t,
            cost,
            Bitboard::EMPTY,
            mana::Paying::entry(s, t, entry),
        )
    })
}

/// The cards in `player`'s graveyard that delve could exile for the spell whose card is in
/// `slot`.
pub(super) fn delve_candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> Bitboard<L::Slot> {
    let CostPart::Chosen(action, chosen) = DELVE else {
        unreachable!("delve exiles chosen cards");
    };
    candidates(s, t, player, slot, action, &chosen)
}

/// The most of `cards`, those delve could exile, it may exile for a spell of `face` cast with
/// the options `costs`: as many as leave enough for the spell's parts that also take cards
/// from the graveyard, such as escape's "exile three other cards from your graveyard". Delve
/// exiles its cards as the mana is paid, before those parts ([`super::parts::pay`] says why), and
/// [CR 601.2h] says "The player pays the total cost", so delve may not take the cards a later
/// part needs. Every such part in the card table takes any card ([`ESCAPE_EXILES`]), as delve
/// does, so a count is enough.
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
/// [`ESCAPE_EXILES`]: crate::card::ESCAPE_EXILES
pub(super) fn delve_most<S: SlotId>(face: &Face, costs: Castings, cards: Bitboard<S>) -> u8 {
    let held: u32 = face
        .cost_parts(costs)
        .map(|part| match part {
            CostPart::Chosen(
                _,
                Chosen {
                    zone: Zone::Graveyard,
                    measure: Measure::Count(n),
                    ..
                },
            ) => u32::from(*n),
            CostPart::This(_)
            | CostPart::Chosen(..)
            | CostPart::Loyalty(_)
            | CostPart::Life(_)
            | CostPart::PayCounters(..)
            | CostPart::OneOf(_)
            | CostPart::DiscardHand
            | CostPart::Materials(_) => 0,
        })
        .sum();
    // Graveyard cards available for delve after reserving held cards; floors at 0.
    u8::try_from(cards.count().saturating_sub(held)).unwrap_or(u8::MAX)
}

/// Links `cards`, which delve has just exiled for the spell on top of the stack, to that
/// spell, so that the spell, and the permanent it becomes, can read them as the cards
/// "exiled with" it ([`Objects::ExiledWithThis`]), as Murktide Regent's "enters with a +1/+1
/// counter on it for each instant and sorcery card exiled with it" does
/// ([CR 607.2q](https://yawgatog.com/resources/magic-rules/#R6072q)): "If a permanent spell has
/// an ability printed on it that allows one or more cards to be exiled while paying a cost to
/// cast it and the permanent that spell becomes has an ability that refers to cards 'exiled
/// with [this object],' those abilities are linked." The link moves to the permanent as the
/// spell resolves (`stack::resolve`).
///
/// A spell whose face never reads the cards exiled with it writes nothing, so Treasure
/// Cruise's cards take no room in the memo store.
#[cold]
#[inline(never)]
#[allow(clippy::disallowed_methods, reason = "the face being cast")]
pub(super) fn link_exiled<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    cards: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let entry = super::steps::top(s);
    let Some(spell) = entry.spell() else {
        return Ok(());
    };
    let face = t.def(entry.card()).face(entry.face());
    if !t.can(Capability::PaysWithObjects) || !reads_exiled_with(face) {
        return Ok(());
    }
    let exiled = cards & s.in_zone(Zone::Exile);
    link(
        &mut Game::new(s, t, sink),
        exiled,
        spell,
        LinkKind::ExiledWith,
    )
}

/// Whether an ability of `face`, or one it grants, refers to the cards exiled with its object.
fn reads_exiled_with(face: &Face) -> bool {
    let mut reads = false;
    for ability in face.abilities.iter().chain(face.grants) {
        ability.walk(&mut |node| {
            reads |= matches!(node, Node::Objects(Objects::ExiledWithThis));
        });
    }
    reads
}
