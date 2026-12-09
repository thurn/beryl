//! The library shuffle that sets selected cards aside and places them on top.
//!
//! Implements: none. The rules for shuffling belong to the rules crate.

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, PileCards, Piles, Queue};
use crate::state::{State, Zone, ZoneKey};

impl<L: Layout> State<L> {
    /// Randomizes the library below `on_top`, keeping those cards in their relative order.
    /// See [CR 701.24b]: "the found cards aren't included in the shuffle, even though
    /// they remain in the library at that time." All public handles in the library are
    /// rebound, including those for the known cards, so an opponent who knew a card before
    /// the search cannot tell if it was picked by tracking its old handle.
    /// Returns the new handles of the cards placed on top, known to the searching player.
    ///
    /// [CR 701.24b]: https://yawgatog.com/resources/magic-rules/#R70124b
    #[cold]
    #[inline(never)]
    pub fn shuffle_library_under(
        &mut self,
        player: Seat,
        on_top: Bitboard<L::Slot>,
    ) -> Result<Bitboard<L::Slot>, Full> {
        let pile = self.pile_of(player);
        let mut libraries = self.zones.library.clone();
        let slots = libraries.list_mut(pile);
        let library = self.zone(ZoneKey::Of(player, Zone::Library));
        debug_assert!((on_top & !library).is_empty());
        let mut cards: PileCards<L> = Default::default();
        for &slot in slots.iter() {
            if self.object(slot).incarnation == u16::MAX {
                return Err(Full::here());
            }
            if !on_top.contains(slot) {
                cards.push(self.object(slot).card)?;
            }
        }
        let below = cards.len();
        for &slot in slots.iter().filter(|&&slot| on_top.contains(slot)) {
            cards.push(self.object(slot).card)?;
        }

        let mut rng = self.rng.shuffle;
        rng.shuffle(&mut cards.as_mut_slice()[..below]);
        rng.shuffle(slots);
        for (&slot, &card) in slots.iter().zip(cards.iter()) {
            let object = self.object_mut(slot);
            object.card = card;
            object.incarnation += 1;
        }
        let top = slots[below..].iter().copied().collect();
        self.zones.library.list_mut(pile).copy_from_slice(slots);
        self.rng.shuffle = rng;
        self.forget_rebound(library);
        self.knowledge[player.index()] |= top;
        if let Some(sharer) = self.sharer(player) {
            self.knowledge[sharer.index()] |= top;
        }
        Ok(top)
    }
}
