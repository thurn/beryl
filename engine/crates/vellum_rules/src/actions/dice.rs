//! Rolling a die (see [CR 706](https://yawgatog.com/resources/magic-rules/#R706)).
//!
//! Implements: CR 706.1, CR 706.2, CR 706.3

use vellum_card::{DieResult, Effect, Players};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::chance;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::Event;
use crate::state::ObjectRef;

/// `player` rolls a die with `sides` faces, for an effect of `source` if it has one, and the
/// result is returned ([CR 706.1a]): "the die must have N equally likely outcomes, numbered
/// from 1 to N." One draw from the game's randomness decides it (architecture §14), or while
/// a save replays, its record ([`chance`]).
///
/// The result is the natural result ([CR 706.2]): "After the roll, the number indicated on
/// the top face of the die before any modifiers is the natural result." No effect modifies a
/// roll yet, so it is also the final result.
///
/// [CR 706.1a]: https://yawgatog.com/resources/magic-rules/#R7061a
/// [CR 706.2]: https://yawgatog.com/resources/magic-rules/#R7062
pub fn roll<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    sides: u8,
    source: Option<ObjectRef<L>>,
) -> Result<u8, Full> {
    let result = chance::roll(game.state, game.sink, player, sides)?;
    game.settle(Event::DieRolled {
        player,
        sides,
        result,
        source,
    })?;
    Ok(result)
}

/// [`Effect::RollDie`]: "Roll a d[sides]." and its results table, all one ability
/// ([CR 706.3b]): "An instruction to roll one or more dice, ... any additional instructions
/// based on the result of the roll, and the associated results table are all part of one
/// ability." So the row's instructions run in the same resolution, and no player gets
/// priority between the roll and them.
///
/// The row the result falls in runs ([CR 706.3a]): "use the result to determine which effect
/// listed on the results table happens, if any." A result in no row does nothing more. The
/// first instruction of the row, or the instruction after an empty table, reads the result
/// as [`vellum_card::Amount::ThatMany`], so "equal to the result" is said that way.
///
/// [CR 706.3a]: https://yawgatog.com/resources/magic-rules/#R7063a
/// [CR 706.3b]: https://yawgatog.com/resources/magic-rules/#R7063b
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    sides: u8,
    results: &'static [DieResult],
) -> Result<Outcome<L>, Stop> {
    let Some(player) = run.one(players) else {
        return Ok(Outcome::NOTHING);
    };
    let source = run.resolution().source();
    let result = roll(run.game(), player, sides, source)?;
    let rolled = Outcome::of(Bitboard::EMPTY, u32::from(result))?;
    let Some(row) = Effect::die_row(results, result) else {
        return Ok(rolled);
    };
    run.carry_out_sequence_after(rolled, row.effect)
}
