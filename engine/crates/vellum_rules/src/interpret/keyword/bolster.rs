//! Bolster ([CR 701.39]).
//!
//! [CR 701.39]: https://yawgatog.com/resources/magic-rules/#R70139

use vellum_card::{Amount, Players, Prompt, Purpose, Types};
use vellum_kernel::Number as _;

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::Layout;
use crate::state::CounterKind;
use crate::zones::counters;

/// [`KeywordEffect::Bolster`](vellum_card::KeywordEffect::Bolster) ([CR 701.39a]): "“Bolster
/// N” means “Choose a creature you control with the least toughness or tied for least
/// toughness among creatures you control. Put N +1/+1 counters on that creature.”"
///
/// Each player does it in turn order. The creature is chosen as the instruction resolves
/// (see [CR 608.2d]): "If an effect of a spell or ability offers any choices other than choices
/// already made as part of casting the spell, activating the ability, or otherwise putting the
/// spell or ability on the stack, the player announces these while applying the effect." The
/// choice is not a target, so hexproof and protection do not stop it. Toughness is read as
/// it is now, with every continuous effect applied. The player is asked only when creatures
/// are tied; a player who controls no creature does nothing, and with N of 0 nobody chooses
/// and no counter is put. The outcome is the creatures chosen.
///
/// [CR 701.39a]: https://yawgatog.com/resources/magic-rules/#R70139a
/// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().amount(count)?;
    let mut bolstered = Bitboard::EMPTY;
    if count.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        let least = least_toughness(game, player);
        let slot = match least.sole() {
            Some(slot) => slot,
            None if least.is_empty() => continue,
            None => {
                let prompt = Prompt::new(Purpose::Choose).most(1);
                choices::pick(game, resolution, player, least, prompt)?
            }
        };
        let creature = game
            .state
            .permanent_at(slot)
            .expect("a creature on the battlefield");
        // Bolstering is an effect's instruction, so an effect puts the counters.
        counters::add(game, creature, CounterKind::PlusOne, count, true)?;
        bolstered.insert(slot);
    }
    Ok(Outcome::acted_on(run.state(), bolstered))
}

/// The creatures `player` controls with the least toughness among them.
fn least_toughness<L: Layout>(game: &Game<'_, L>, player: Seat) -> Bitboard<L::Slot> {
    let (s, t) = (game.state(), game.table());
    let creatures = s
        .permanents()
        .slots()
        .filter(|slot| s.controller(slot) == player && s.types(t, slot).contains(Types::CREATURE));
    match creatures.min(|slot| s.toughness(t, slot)) {
        Some(least) => creatures.filter(|slot| s.toughness(t, slot) == least),
        None => Bitboard::EMPTY,
    }
}
