//! What the zone-change pipeline notes as a permanent leaves the battlefield, for the cards that
//! ask about it later in the turn.
//!
//! Implements: none. Revolt is an ability word; [`super`] runs the zone change itself.

use super::PreparedMove;
use crate::layout::Layout;
use crate::state::{State, TurnFlag, Zone};
use crate::table::GameTable;

/// Notes of each permanent of the batch that leaves the battlefield that a permanent its
/// controller controlled left this turn (see CR 603.6c: "Leaves-the-battlefield abilities
/// trigger when a permanent moves from the battlefield to another zone"). Phasing out moves
/// nothing (see CR 702.26d), so it never comes here.
#[cold]
#[inline(never)]
pub(super) fn note_left_battlefield<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    moves: &[PreparedMove<L>],
) {
    for &(slot, from, dest, _, _) in moves {
        if from == Zone::Battlefield && dest != Zone::Battlefield {
            let controller = s.controller(slot);
            s.flag_turn(t, TurnFlag::LeftBattlefield, controller);
        }
    }
}
