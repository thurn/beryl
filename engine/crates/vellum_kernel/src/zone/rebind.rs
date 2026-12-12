//! Dealing the identities of the cards in a library anew among its slots, as a shuffle or a
//! random placement does, while a token in the library keeps its own.
//!
//! Implements: none. Deals identities under its parent module's CR 701.20d.

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::{Layout, PileCards, Queue, Table};
use crate::rng::SplitMix64;
use crate::state::State;

impl<L: Layout> State<L> {
    /// Deals the identities of the cards in `slots`, all in one library, anew among those slots
    /// at random, as cards put there in a random order are: `rebind` with the shuffle stream,
    /// which draws every deal of identities. So a change of that stream alone says whether
    /// identities were dealt anew ([`State::keep_seen`]): the other stream also draws picks
    /// and coin flips, which a paused resolution replays from its record.
    pub fn rebind_at_random(&mut self, slots: &[L::Slot]) -> Result<(), Full> {
        let mut rng = self.rng.shuffle;
        self.rebind(slots, &mut rng)?;
        self.rng.shuffle = rng;
        Ok(())
    }

    /// Deals the identities of the cards in `slots`, all in one library, anew among those slots
    /// with `rng`, and every player forgets them: the slots are public handles (architecture §13),
    /// so this is how cards come to be in an order no player knows. Each becomes a new object
    /// ([CR 701.20d]): "If cards in a player's library are shuffled or otherwise reordered, any
    /// revealed cards that are reordered stop being revealed and become new objects."
    ///
    /// A token put into a library keeps its slot and identity, as a token's slot is in the
    /// shared pool of tokens, where the state-based action that ends it looks (see
    /// [CR 704.5d]): "If a token is in a zone other than the battlefield, it ceases to exist."
    /// Dealt to a card's slot, it would never cease to exist, and a card dealt to its slot
    /// would.
    ///
    /// [CR 701.20d]: https://yawgatog.com/resources/magic-rules/#R70120d
    /// [CR 704.5d]: https://yawgatog.com/resources/magic-rules/#R7045d
    pub(crate) fn rebind(&mut self, slots: &[L::Slot], rng: &mut SplitMix64) -> Result<(), Full> {
        let mut rebound = Bitboard::EMPTY;
        let mut cards: PileCards<L> = Default::default();
        let mut tokens = false;
        for &slot in slots {
            // A library never holds more than its owner's deck slots, or a shared deck's.
            let object = self.object(slot);
            if object.incarnation == u16::MAX || rebound.contains(slot) {
                return Err(Full::here());
            }
            rebound.insert(slot);
            tokens |= object.is_token();
            cards.push_bounded(object.card);
        }
        if tokens {
            self.rebind_around_tokens(slots, rng);
        } else {
            rng.shuffle(cards.as_mut_slice());
            for (&slot, &card) in slots.iter().zip(cards.iter()) {
                let o = self.object_mut(slot);
                o.card = card;
                o.incarnation += 1;
            }
        }
        self.forget_rebound(rebound);
        Ok(())
    }

    /// [`Self::rebind`] when a token is among `slots`, out of line: a token is in a library
    /// only until the state-based actions next look. Deals the identities of the cards alone
    /// among the cards' slots.
    #[cold]
    #[inline(never)]
    fn rebind_around_tokens(&mut self, slots: &[L::Slot], rng: &mut SplitMix64) {
        let mut cards: PileCards<L> = Default::default();
        for &slot in slots {
            let object = self.object(slot);
            if !object.is_token() {
                cards.push_bounded(object.card);
            }
        }
        rng.shuffle(cards.as_mut_slice());
        let mut dealt = cards.iter();
        for &slot in slots {
            if self.object(slot).is_token() {
                continue;
            }
            let card = *dealt.next().expect("a card for each card's slot");
            let o = self.object_mut(slot);
            o.card = card;
            o.incarnation += 1;
        }
    }

    #[inline]
    pub(super) fn forget_rebound(&mut self, rebound: Bitboard<L::Slot>) {
        self.forget_all_stored(rebound);
        for known in self.knowledge.as_mut_slice() {
            *known &= !rebound;
        }
    }
}
