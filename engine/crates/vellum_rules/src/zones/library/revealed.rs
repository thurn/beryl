//! Library effects that reveal the cards before choosing among them.
//!
//! Implements: none. Uses the library's ordering and the kernel's reveal and zone moves.

use vellum_card::{DistinctTypes, Filter, prompt};

use super::may_take_from_look;
use crate::actions::reveal;
use crate::bitboard::Bitboard;
use crate::card::{Prompt, Purpose, Stop};
use crate::decision::{Decision, DecisionKind};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::choices;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Reason;
use crate::resolution::{Resolution, picked};
use crate::state::Zone;
use crate::zones;

/// Reveals the full set before asking whether to take one card (see CR 701.20a).
#[cold]
#[inline(never)]
pub(super) fn take_one<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    looked: Bitboard<L::Slot>,
    count: u16,
    filter: Filter,
) -> Result<Bitboard<L::Slot>, Stop> {
    reveal_dig(game, player, looked)?;
    may_take_from_look(game, resolution, player, looked, count, filter, false)
}

/// Moves the remaining cards together to their owners' graveyards
/// (see [CR 400.3](https://yawgatog.com/resources/magic-rules/#R4003)): "If an object would go
/// to any library, graveyard, or hand other than its owner's, it goes to its owner's
/// corresponding zone."
#[cold]
#[inline(never)]
pub(super) fn rest_to_graveyard<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
) -> Result<(), Full> {
    zones::move_all_by(game, player, cards, Zone::Graveyard, Reason::Effect)
}

/// Exiles the remaining cards together, face up
/// (see [CR 406.3](https://yawgatog.com/resources/magic-rules/#R4063)): "Exiled cards are, by
/// default, kept face up and may be examined by any player at any time."
#[cold]
#[inline(never)]
pub(super) fn rest_to_exile<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
) -> Result<(), Full> {
    zones::move_all_by(game, player, cards, Zone::Exile, Reason::Effect)
}

/// Reveals the cards of this look to both players
/// (see [CR 701.20a](https://yawgatog.com/resources/magic-rules/#R70120a)): "To reveal a
/// card, show that card to all players for a brief time."
#[cold]
#[inline(never)]
fn reveal_dig<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
) -> Result<(), Full> {
    for &slot in game.state.in_game_order(game.table, cards)?.iter() {
        reveal::reveal(game, player, slot);
    }
    Ok(())
}

/// Takes a set of revealed cards with distinct card types. Each card contributes at most
/// one of its own types (see [CR 205.2b]): "Some objects have more than one card type (for
/// example, an artifact creature). Such objects satisfy the criteria for any effect that
/// applies to any of their card types."
///
/// [CR 205.2b]: https://yawgatog.com/resources/magic-rules/#R2052b
#[cold]
#[inline(never)]
pub(super) fn take_by_type<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    revealed: Bitboard<L::Slot>,
) -> Result<Bitboard<L::Slot>, Stop> {
    reveal_dig(game, player, revealed)?;
    let types = |game: &Game<'_, L>, slot| game.state.types(game.table, slot);
    // Each successful addition grows the matching by one. If no remaining card can extend
    // it, the matching is maximum.
    let count = u16::try_from(revealed.count()).unwrap_or(u16::MAX);
    let mut maximum = DistinctTypes::default();
    let most: u16 = game
        .state
        .library_cards_from_top(player)
        .take(usize::from(count))
        .map(|slot| u16::from(maximum.try_add(types(game, slot))))
        .sum();
    let prompt = Prompt::new(Purpose::TakeByType)
        .count(count)
        .most(most)
        .places(prompt::Place::Hand, prompt::Place::None);
    let mut taken = Bitboard::EMPTY;
    let mut matching = DistinctTypes::default();
    for _ in 0..most {
        let offered = (revealed & !taken).filter(|slot| matching.accepts(types(game, slot)));
        let options = choices::pick_or_end_options(game, offered)?;
        let decision = Decision::options(player, DecisionKind::ChooseUpTo, options, prompt);
        let answer = resolution.answer(game, &decision)?;
        let Some(slot) = picked(&decision, answer) else {
            break;
        };
        let added = matching.try_add(types(game, slot));
        debug_assert!(added);
        taken.insert(slot);
    }
    zones::move_all_by(game, player, taken, Zone::Hand, Reason::Effect)?;
    Ok(taken)
}
