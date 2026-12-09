//! Exiling cards face down, as foretell and Beseech the Mirror do.
//!
//! Implements: none. Moves cards to exile for the kernel's mutator that turns them face down.
//!
//! The mutator also decides who still knows each card (see CR 406.3). This module moves the
//! cards first, with the replacements and triggers of any move to exile.

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::Reason;
use crate::state::Zone;

/// Exiles `cards` face down, taken by `player` from a shared zone (see [CR 406.3]): "Cards
/// "exiled face down" can't be examined by any player except when instructions allow it."
/// Each player who knew a card before it moved still knows it: its owner, who saw it in their
/// hand, or the player who found it searching. Foretell lets the owner look at it (see
/// [CR 702.143a]): "That player may look at that card as long as it remains in exile." A card
/// a replacement put elsewhere stays face up there.
///
/// [CR 406.3]: https://yawgatog.com/resources/magic-rules/#R4063
/// [CR 702.143a]: https://yawgatog.com/resources/magic-rules/#R702143a
pub fn exile_face_down_by<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
    reason: Reason,
) -> Result<(), Full> {
    let s = &*game.state;
    let before = cards.fold(Vec::new(), |mut before, slot| {
        let from_hand = s.object(slot).zone() == Zone::Hand;
        before.push((s.object_ref(slot), s.who_knows(slot), from_hand));
        before
    });
    super::move_all_by(game, player, cards, Zone::Exile, reason)?;
    for (card, knew, from_hand) in before {
        let s = &mut *game.state;
        if !s.is_current(card) && s.object(card.slot).zone() == Zone::Exile {
            s.turn_face_down_in_exile(card.slot, knew, from_hand);
        }
    }
    Ok(())
}
