//! Reveal (see [CR 701.20](https://yawgatog.com/resources/magic-rules/#R70120)).
//!
//! Implements: none. Delegates revealing a card to the kernel's knowledge store.

use crate::bitboard::Bitboard;
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::state::Zone;
use vellum_card::{Filter, Objects, Players};

/// Reveals a card to every player
/// (see [CR 701.20a](https://yawgatog.com/resources/magic-rules/#R70120a)): "To reveal a card,
/// show that card to all players for a brief time." Each player knows it from then on,
/// until it is shuffled or otherwise hidden anew.
#[inline]
pub fn reveal<L: Layout>(game: &mut Game<'_, L>, player: Seat, card: L::Slot) {
    game.state.reveal(game.sink, player, card);
}

/// Reveals the named cards without moving them. The next instruction can refer to the cards
/// shown this way (see CR 701.20a).
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    cards: Objects,
) -> Result<Outcome<L>, Full> {
    let cards = run.elsewhere_than(cards, Zone::Nowhere);
    let player = run.resolution().controller();
    for &slot in run.in_game_order(cards)?.iter() {
        reveal(run.game(), player, slot);
    }
    Ok(Outcome::acted_on(run.state(), cards))
}

/// [`Effect::RevealUntil`](vellum_card::Effect::RevealUntil): "[player] reveals cards from the
/// top of their library until they reveal a [filter] card". Each card is revealed to every
/// player before the filter reads it, so a card whose identity was not yet fixed is fixed
/// first. With no such card the whole library is revealed (see [CR 609.3]): "If an effect
/// attempts to do something impossible, it does only as much as possible." The cards stay in
/// the library. The outcome is every revealed card, and its `last` is the one that matched.
///
/// [CR 609.3]: https://yawgatog.com/resources/magic-rules/#R6093
#[cold]
#[inline(never)]
pub(crate) fn until_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Players,
    filter: Filter,
) -> Outcome<L> {
    let Some(revealer) = run.one(player) else {
        return Outcome::NOTHING;
    };
    let (game, resolving) = run.resolving();
    let words = resolving.words(game);
    let you = resolving.entry.controller();
    let x = vellum_kernel::UnsignedNumber::to_u32_saturating(resolving.entry.x);
    let mut shown = Bitboard::EMPTY;
    let mut last = None;
    // Read the library anew for each card: revealing a card may fix which card it is.
    loop {
        let next =
            (game.state.library_cards_from_top(revealer)).find(|&slot| !shown.contains(slot));
        let Some(slot) = next else { break };
        reveal(game, revealer, slot);
        shown.insert(slot);
        if filter.matches_x(game.state, game.table, slot, you, &words, x) {
            last = Some(slot);
            break;
        }
    }
    Outcome {
        last,
        ..Outcome::acted_on(game.state, shown)
    }
}
