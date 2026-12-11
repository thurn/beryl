//! A card a replacement effect puts into its owner's library to be revealed and shuffled there:
//! "reveal Darksteel Colossus and shuffle it into its owner's library instead"
//! ([`Rewrite::RevealAndShuffleIntoLibrary`]).
//!
//! A card that leaves a hand or a library is revealed before it moves (see CR 701.20a: "To
//! reveal a card, show that card to all players for a brief time."); one that leaves the
//! battlefield, a graveyard, exile or the stack was already seen by every player. Once the
//! batch has moved, each owner whose library received such a card shuffles it once, in turn
//! order (see CR 701.24a), and players who share a library shuffle it once.
//!
//! Implements: none. Reveals and shuffles as `actions::reveal` and `actions::shuffle` do.
//!
//! [`Rewrite::RevealAndShuffleIntoLibrary`]: vellum_card::Rewrite::RevealAndShuffleIntoLibrary

use super::PreparedMove;
use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::{Event, Sink};
use crate::state::{State, Zone};

/// Reveals each card of `shuffled` among `moves` that is in a hand or a library, by its owner, and returns
/// the owners who shuffle once the batch has moved. Read before the move, while each card
/// still has the owner whose library it goes to.
#[cold]
#[inline(never)]
pub(super) fn reveal<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    shuffled: Bitboard<L::Slot>,
    moves: &[PreparedMove<L>],
) -> PlayerSet {
    let mut owners = PlayerSet::NOBODY;
    for &(slot, ..) in moves {
        if !shuffled.contains(slot) {
            continue;
        }
        let Some(owner) = s.object(slot).owner() else {
            continue;
        };
        owners.insert(owner);
        if matches!(s.object(slot).zone(), Zone::Hand | Zone::Library) {
            s.reveal(sink, owner, slot);
        }
    }
    owners
}

/// Shuffles the library of each of `owners`, in turn order, once: players who share a library
/// shuffle it once, by the first of them (see CR 701.24a: "randomize the cards within it so
/// that no player knows their order"), since shuffling it again changes nothing a player knows.
#[cold]
#[inline(never)]
pub(super) fn shuffle<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    owners: PlayerSet,
) -> Result<(), Full> {
    let libraries = if s.shares_zones() { 1 } else { usize::MAX };
    for player in s.players_in_turn_order(owners).take(libraries) {
        s.shuffle_library(player)?;
        sink.note(Event::LibraryShuffled { player });
    }
    Ok(())
}
