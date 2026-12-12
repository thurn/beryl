//! Blight as an instruction ([CR 701.68]).
//!
//! [CR 701.68]: https://yawgatog.com/resources/magic-rules/#R70168

use vellum_card::{Amount, Players, Prompt, Purpose, Types};
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::Layout;
use crate::state::CounterKind;
use crate::zones::counters;

/// [`KeywordEffect::Blight`](vellum_card::KeywordEffect::Blight) ([CR 701.68a]): "To 'blight
/// N' means to put N -1/-1 counters on a creature you control."
///
/// Each player does it in turn order. The creature is chosen as the instruction resolves
/// (see CR 608.2d), and is no target, so hexproof and protection do not stop it. It need not
/// survive the counters. A player who controls one creature is not asked, and one who controls
/// none does nothing. The outcome is the creatures blighted, the "blighted creature"
/// ([CR 701.68c]): "This phrase refers to the object that the player who was instructed to
/// blight chose to put -1/-1 counters on when blighting."
///
/// [CR 701.68a]: https://yawgatog.com/resources/magic-rules/#R70168a
/// [CR 701.68c]: https://yawgatog.com/resources/magic-rules/#R70168c
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().amount(count)?;
    let mut blighted = Bitboard::EMPTY;
    if count.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        let (s, t) = (game.state(), game.table());
        let creatures = s.permanents().slots().filter(|slot| {
            s.controller(slot) == player && s.types(t, slot).contains(Types::CREATURE)
        });
        let slot = match creatures.sole() {
            Some(slot) => slot,
            None if creatures.is_empty() => continue,
            None => {
                let counters = u16::try_from(count.to_u64()).unwrap_or(u16::MAX);
                let prompt = Prompt::new(Purpose::Blight).count(counters).most(1);
                choices::pick(game, resolution, player, creatures, prompt)?
            }
        };
        let creature = game
            .state
            .permanent_at(slot)
            .expect("a creature on the battlefield");
        // Blighting is an effect's instruction, so an effect puts the counters.
        counters::add(game, creature, CounterKind::MinusOne, count, true)?;
        blighted.insert(slot);
    }
    Ok(Outcome::acted_on(run.state(), blighted))
}
