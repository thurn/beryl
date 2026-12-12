//! Flipping a coin for a win-or-lose result.
//!
//! Implements: CR 705.2

use vellum_card::Players;

use crate::bitboard::Bitboard;
use crate::chance;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::Event;
use crate::state::ObjectRef;

/// `player` flips a coin for an effect of `source`. Returns whether they won the flip
/// ([CR 705.2](https://yawgatog.com/resources/magic-rules/#R7052)): "the player that flips
/// the coin calls 'heads' or 'tails.' If the call matches the result, the player wins the
/// flip." A fair coin against any call is a fair win, so one draw from the game's
/// randomness decides it (architecture §14), or while a save replays, its record
/// ([`chance`]).
pub fn flip<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    source: ObjectRef<L>,
) -> Result<bool, Full> {
    let won = chance::flip(game.state, game.sink, player)?;
    game.settle(Event::CoinFlip {
        player,
        won,
        source,
    })?;
    Ok(won)
}

/// [`Effect::FlipCoin`](vellum_card::Effect::FlipCoin): "[Player] flips a coin" (CR 705.2),
/// for the source of what is resolving. The outcome is the flips won, so it did something
/// when the player won theirs
/// ([`Condition::WonFlip`](vellum_card::Condition::WonFlip)).
///
/// An ability with no source, such as an emblem's, does nothing here
/// ([`Resolution::needed_source`](crate::resolution::Resolution::needed_source)).
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
) -> Result<Outcome<L>, Full> {
    let Some(source) = run.resolution().needed_source() else {
        return Ok(Outcome::NOTHING);
    };
    let mut won = 0;
    for player in run.in_turn_order(players) {
        won += u32::from(flip(run.game(), player, source)?);
    }
    Outcome::of(Bitboard::EMPTY, won)
}
