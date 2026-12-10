//! Whether a player could begin to cast a card now, for a special action that may be taken
//! only then: suspend's ([CR 702.62a]): "If you could begin to cast this card by putting it onto
//! the stack from your hand, you may pay [cost] and exile it with N time counters on it."
//!
//! Only the card's timing and what prohibits casting it count ([CR 116.2f]): "A player who
//! has a card with suspend in their hand may exile that card. This is a special action. A
//! player can take this action any time they have priority, but only if they could begin to
//! cast that card by putting it onto the stack." Whether the player could pay its costs or
//! choose its targets does not.
//!
//! [CR 702.62a]: https://yawgatog.com/resources/magic-rules/#R70262a
//! [CR 116.2f]: https://yawgatog.com/resources/magic-rules/#R1162f
//!
//! Implements: CR 116.2f, CR 702.62

use crate::card::FaceIx;
use crate::continuous::rule_change::prohibits_cast;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::State;
use crate::table::GameTable;

use super::{From, Situation, in_time, split_second};

/// Whether `player` could begin to cast the card in `slot` now, by its front face: the card's
/// type and the timing rules allow it (a sorcery-speed card in their main phase with the stack
/// empty, an instant or a card with flash whenever they have priority), no rule or effect
/// prohibits casting it, and no spell with split second is on the stack (see the module's
/// comment). Its costs and targets are not read.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face the card would be cast with (see CR 601.2a)"
)]
pub(crate) fn could_begin_to_cast<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> bool {
    let now = Situation::<L, false>::of(player);
    let spell = || s.copiable(slot).turned(t, FaceIx::FRONT);
    let face = spell().face(t);
    in_time(s, t, &now, face, From::Priority)
        && !split_second::locks(s, t)
        && !prohibits_cast(s, t, player, slot, spell, face, || 0, &now.probe)
}
