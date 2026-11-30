//! Matching draws after the exempt first draw of a draw step.
//!
//! Implements: none. Filters the draw event after its cards have been counted.

use beryl_kernel::Number as _;

use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{Count, State, TurnStep};

/// A draw event is settled as soon as its consecutive cards have been counted. See
/// [CR 121.2](https://yawgatog.com/resources/magic-rules/#R1212): "that player performs that
/// many individual card draws." The event includes
/// the first draw of the player's own draw step (see [CR 504.1]: "First, the active player
/// draws a card") exactly when it accounts for every draw so far in that step.
///
/// [CR 504.1]: https://yawgatog.com/resources/magic-rules/#R5041
#[cold]
#[inline(never)]
pub(super) fn extra_draws<L: Layout>(s: &State<L>, player: Seat, cards: u8) -> u8 {
    let turn = s.turn();
    let includes_first = cards > 0
        && turn.step() == TurnStep::Draw
        && turn.active() == player
        && s.counted(Count::DrewInDrawStep, player).to_i64() == i64::from(cards);
    cards - u8::from(includes_first)
}
