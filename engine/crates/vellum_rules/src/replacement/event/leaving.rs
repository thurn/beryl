//! What a batch of zone changes reads of the objects leaving their zones before they move: the
//! look-back trigger matching of the permanents leaving the battlefield and the cards leaving a
//! graveyard, and the cards of merged or melded permanents that leave together.
//!
//! Implements: none. The trigger module matches look-back triggers (CR 603.10a).

use super::{MoveReasons, PreparedMove};
use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::Layout;
use crate::stack::trigger;
use crate::state::{State, Zone};
use crate::table::GameTable;
use crate::zones::piles;

/// Matches the look-back triggers of the batch `moves`, each of which moves for the reason
/// `reasons` gives it, before any of them moves.
#[inline]
pub(super) fn look_back<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    moves: &[PreparedMove<L>],
    reasons: MoveReasons<'_, L::Slot>,
) -> Result<(), Full> {
    // The permanents of the batch, each with where it goes and why: a permanent sacrificed is
    // still sacrificed when a replacement effect moves it elsewhere. Read from the moves rather
    // than kept in a queue of their own, which every zone move would fill even in a game where
    // nothing looks back.
    let leaving = moves
        .iter()
        .filter(|&&(_, from, _, _, _)| from == Zone::Battlefield)
        .map(move |&(slot, _, dest, _, _)| (slot, dest, reasons.for_slot(slot)));
    // The cards of the batch leaving a graveyard, each with where it goes and why, which only a
    // game with an ability that triggers on one reads.
    let leaving_graveyards = moves
        .iter()
        .filter(|&&(_, from, _, _, _)| from == Zone::Graveyard)
        .map(|&(slot, _, dest, _, _)| (slot, dest, reasons.for_slot(slot)));
    trigger::match_look_back(s, t, leaving, leaving_graveyards)
}

/// The cards of merged or melded permanents among `moves` going to a graveyard or library,
/// which their owners arrange once the batch has moved ([`piles`]): one AND while no permanent
/// is made of several cards.
#[inline]
pub(super) fn piles<L: Layout>(s: &State<L>, moves: &[PreparedMove<L>]) -> Bitboard<L::Slot> {
    if !s.has_piles() {
        return Bitboard::EMPTY;
    }
    piles::leaving(
        s,
        moves
            .iter()
            .map(|&(slot, from, dest, _, _)| (slot, from, dest)),
    )
}
