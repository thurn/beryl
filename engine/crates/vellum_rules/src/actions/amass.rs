//! Amass ([CR 701.47]).
//!
//! [CR 701.47]: https://yawgatog.com/resources/magic-rules/#R70147
//!
//! Implements: CR 701.47

use vellum_card::{Amount, Army, CounterKind, Players, Prompt, Purpose, Subtype, Types};
use vellum_kernel::Number as _;

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::continuous;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::Layout;
use crate::state::{Duration, LayerChange};
use crate::zones::{counters, tokens};

/// "If you don't control an Army creature, create a 0/0 black [subtype] Army creature token.
/// Choose an Army creature you control. Put N +1/+1 counters on that creature. If it isn't a
/// [subtype], it becomes a [subtype] in addition to its other types" ([CR 701.47a]).
/// The choice uses the battlefield after token creation, including any replacements.
/// Each player completes the action even when part of it was impossible ([CR 701.47b]):
/// "A player 'amassed' after the process described in rule 701.47a is complete".
/// The outcome contains the chosen creatures ([CR 701.47c]): "refer to the creature you
/// chose, whether or not it received counters."
///
/// [CR 701.47a]: https://yawgatog.com/resources/magic-rules/#R70147a
/// [CR 701.47b]: https://yawgatog.com/resources/magic-rules/#R70147b
/// [CR 701.47c]: https://yawgatog.com/resources/magic-rules/#R70147c
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    army: Army,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().amount(count)?;
    let mut amassed = Bitboard::EMPTY;
    let mut did = false;
    for player in run.in_turn_order(players) {
        did = true;
        let (game, resolution) = run.resolving();
        let mut armies = controlled_armies(game, player);
        if armies.is_empty() {
            let token = tokens::predefined(game.table, army.token);
            tokens::create(
                game,
                player,
                token,
                L::Count::ONE,
                tokens::TokenEntry::default(),
            )?;
            armies = controlled_armies(game, player);
        }
        if armies.is_empty() {
            continue;
        }
        let prompt = Prompt::new(Purpose::Choose).most(1);
        let slot = choices::pick(game, resolution, player, armies, prompt)?;
        let chosen = game
            .state
            .permanent_at(slot)
            .expect("an Army on the battlefield");
        counters::add_amass(game, chosen, CounterKind::PlusOne, count, true)?;
        let subtype = army.subtype.read(&resolution.words(game));
        if !game.state.has_subtype(game.table, slot, subtype) {
            let one = game.state.permanents_in(Bitboard::single(slot));
            continuous::start_on_set(
                game,
                resolution,
                one,
                &[LayerChange::AddSubtype(subtype)],
                Duration::Indefinite,
            )?;
        }
        amassed.insert(slot);
    }
    Ok(Outcome {
        did,
        ..Outcome::acted_on(run.state(), amassed)
    })
}

fn controlled_armies<L: Layout>(game: &Game<'_, L>, player: Seat) -> Bitboard<L::Slot> {
    let (s, t) = (game.state(), game.table());
    s.permanents().slots().filter(|slot| {
        s.controller(slot) == player
            && s.types(t, slot).contains(Types::CREATURE)
            && s.has_subtype(t, slot, Subtype::Army)
    })
}
