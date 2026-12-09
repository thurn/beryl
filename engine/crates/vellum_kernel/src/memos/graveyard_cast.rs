//! Ability uses and graveyard casting permissions that expire when the turn ends.
//! Implements: none. Stores which permanents used such a permission for the rules to read.

use super::{Kinds, Layout, Memo, State};

impl<L: Layout> State<L> {
    /// Whether the permanent in `slot` has used its permission to cast a spell from a
    /// graveyard this turn ([`Memo::CastFromGraveyard`]). In a game where no permanent has,
    /// one AND.
    #[inline]
    pub fn cast_from_graveyard_this_turn(&self, slot: L::Slot) -> bool {
        (self.memos).has(Kinds::USED_THIS_TURN, slot, Memo::CastFromGraveyard)
    }

    /// Whether this ability of the permanent has been used this turn.
    pub fn ability_used_this_turn(&self, slot: L::Slot, ability: u8) -> bool {
        self.memos.has(
            Kinds::USED_THIS_TURN,
            slot,
            Memo::AbilityUsedThisTurn(ability),
        )
    }

    /// Records that the permanent used the ability this turn.
    pub fn mark_ability_used(
        &mut self,
        slot: L::Slot,
        ability: u8,
    ) -> Result<(), crate::fixed::Full> {
        self.remember(slot, Memo::AbilityUsedThisTurn(ability))
    }

    /// Clears every once-each-turn restriction as the next turn begins.
    pub(crate) fn forget_used_this_turn(&mut self) {
        if self.memos.kinds.0 & Kinds::USED_THIS_TURN != 0 {
            let done = self.memos.end(|e| {
                !matches!(
                    e.memo,
                    Memo::CastFromGraveyard | Memo::AbilityUsedThisTurn(_)
                )
            });
            self.settle_ended(done);
        }
    }
}
