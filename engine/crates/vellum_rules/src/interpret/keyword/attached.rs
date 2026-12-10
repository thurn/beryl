//! Creating a token attached to an object, as a Role is created (see CR 303.7).

use vellum_card::{CardDef, Objects, Players, Prompt, Purpose};
use vellum_kernel::{Attachment, Number as _};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::{Layout, Queue};
use crate::replacement::event::Entry;
use crate::zones::tokens;

/// [`KeywordEffect::CreateAttached`](vellum_card::KeywordEffect::CreateAttached): "[Player]
/// creates a [token] attached to [object]". The Aura enters attached to the object, which the
/// effect specifies, so nobody chooses what it enchants and it is no target (see CR 303.4f):
/// hexproof and shroud allow it. If the object has left the battlefield, or the Aura could not
/// legally enchant it, the token is not created (see CR 303.4i), as Monstrous Rage's rulings
/// say. When the instruction names several objects, the token is attached to the one in the
/// lowest slot, as an attachment is ([`crate::actions::attach::instruction`]).
///
/// If an effect such as Doubling Season's makes the player create several Roles on the object at
/// once, the player chooses which to keep, as Monstrous Rage's rulings say: that one takes the
/// latest of their timestamps (see CR 613.7m, which orders a player's own simultaneous
/// timestamps by that player's choice through CR 101.4), so the Role state-based action puts the
/// others into the graveyard (see CR 704.5z). The outcome is the tokens created.
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    token: &'static CardDef,
    to: Objects,
) -> Result<Outcome<L>, Stop> {
    let Some(host) = run.permanents(to).slots().min(|slot| slot) else {
        return Ok(Outcome::NOTHING);
    };
    let mut created = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        let host = tokens::stack::split_one(game.state, host)?;
        let what = tokens::predefined(game.table, token);
        let entry = Entry {
            attach: Some(Attachment::Object(host)),
            ..Entry::default()
        };
        let made = tokens::create_entering(game, player, what, L::Count::ONE, entry)?;
        if made.sole().is_none() && !made.is_empty() {
            let prompt = Prompt::new(Purpose::Choose).most(1);
            let kept = choices::pick(game, resolution, player, made, prompt)?;
            let mut order = game.state.in_game_order(game.table, made)?;
            order.retain(|&slot| slot != kept);
            order.push(kept)?;
            game.state.order_timestamps(order.as_slice());
        }
        created |= made;
    }
    Ok(Outcome::acted_on(run.state(), created))
}
