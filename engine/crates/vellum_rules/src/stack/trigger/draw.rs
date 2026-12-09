//! Matching draws after the exempt first draw of a draw step, and the `n`th draw of a turn.
//!
//! Implements: none. Filters the draw event after its cards have been counted.

use vellum_kernel::Number as _;

use vellum_card::{Draws, Trigger, TriggerEvent};

use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{Count, State, TurnStep};

/// How many times `trigger` triggers on a draw of `cards` by `player`: once for each card, whose
/// draws are individual ones (see [CR 121.2](https://yawgatog.com/resources/magic-rules/#R1212)),
/// but the exempt first draw of a draw step ([`extra_draws`]), or once if they include the
/// player's `n`th card this turn ([`nth_among`]).
#[inline]
pub(super) fn times<L: Layout>(s: &State<L>, trigger: &Trigger, player: Seat, cards: u8) -> u8 {
    let TriggerEvent::Draws(draws) = trigger.event else {
        return cards;
    };
    match draws {
        Draws::Each => cards,
        Draws::ExceptFirstInDrawStep => extra_draws(s, player, cards),
        Draws::Nth(n) => nth_among(s, player, cards, n),
    }
}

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

/// 1 if the `cards` just drawn by `player`, already counted, include their `n`th card drawn
/// this turn, and 0 otherwise. The event is settled once its cards are counted, so they are the
/// last `cards` of the count (see
/// [CR 121.2](https://yawgatog.com/resources/magic-rules/#R1212)): "If a player is instructed
/// to draw multiple cards, that player performs that many individual card draws." A draw of
/// four cards with none drawn before holds the third, and triggers once.
#[cold]
#[inline(never)]
pub(super) fn nth_among<L: Layout>(s: &State<L>, player: Seat, cards: u8, n: u8) -> u8 {
    let total = s.counted(Count::CardsDrawn, player).to_i64();
    let before = total - i64::from(cards);
    u8::from(before < i64::from(n) && i64::from(n) <= total)
}
