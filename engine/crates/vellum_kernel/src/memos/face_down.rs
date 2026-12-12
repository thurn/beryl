//! What a face-down permanent remembers of how it was cast.
//!
//! Implements: none. Reads the memos of a face-down spell and the permanent it becomes.

use super::{Kinds, Layout, Memo, State};

impl<L: Layout> State<L> {
    /// Whether the face-down spell or permanent in `slot` is turned face up as it is used
    /// ([`Memo::TurnsUpWhenUsed`]). With nothing in the game that remembers it, one AND.
    #[inline]
    pub fn turns_up_when_used(&self, slot: L::Slot) -> bool {
        (self.memos).has(Kinds::TURNS_UP, slot, Memo::TurnsUpWhenUsed)
    }

    /// Whether the permanent in `slot` entered by resolving a face-down morph spell.
    pub fn morphed(&self, slot: L::Slot) -> bool {
        self.memos.has(Kinds::MORPHED, slot, Memo::Morphed)
    }

    /// Whether the permanent in `slot` is face down because it was manifested or cloaked, so
    /// that it can be turned face up for its mana cost if its card is a creature card (see
    /// CR 701.40b and see CR 701.58b). Such a permanent remembers it ([`Memo::Manifested`]),
    /// except one manifested by manifest dread, which remembers nothing; and so is any
    /// face-down permanent that is not a face-down spell resolved ([`Memo::Morphed`]).
    pub fn manifested(&self, slot: L::Slot) -> bool {
        self.object(slot).face().is_face_down()
            && (self.memos.has(Kinds::MORPHED, slot, Memo::Manifested) || !self.morphed(slot))
    }
}
