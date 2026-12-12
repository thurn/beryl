//! Class, Case, monstrous and Ring-bearer designations in the memo store.
//! Implements: none. Stores designations for rules to read.

use super::{Full, Kinds, Layout, Memo, Queue, Seat, State};

impl<L: Layout> State<L> {
    /// The permanent's level (see [CR 717.2d]): without a designation, "it is treated as
    /// though its level is 1."
    ///
    /// [CR 717.2d]: https://yawgatog.com/resources/magic-rules/#R7172d
    pub fn class_level(&self, slot: L::Slot) -> u8 {
        let level = |memo| {
            if let Memo::ClassLevel(n) = memo {
                Some(n)
            } else {
                None
            }
        };
        self.memos
            .find(Kinds::CLASS_LEVEL, slot, level)
            .unwrap_or(1)
    }

    /// Changes a permanent's Class level, keeping only its current designation.
    ///
    /// # Errors
    ///
    /// If a first designation has no room in the memo store.
    pub fn set_class_level(&mut self, slot: L::Slot, level: u8) -> Result<(), Full> {
        debug_assert!(level > 1);
        if self.memos.kinds.0 & Kinds::CLASS_LEVEL != 0
            && let Some(entry) = self
                .memos
                .entries
                .as_mut_slice()
                .iter_mut()
                .find(|e| e.slot == slot && matches!(e.memo, Memo::ClassLevel(_)))
        {
            entry.memo = Memo::ClassLevel(level);
            self.flags.derived_dirty = true;
            Ok(())
        } else {
            self.remember(slot, Memo::ClassLevel(level))
        }
    }

    /// Whether the object in this slot has the solved designation (see CR 720.3b).
    pub fn is_solved(&self, slot: L::Slot) -> bool {
        self.memos.has(Kinds::SOLVED, slot, Memo::Solved)
    }

    /// Whether the permanent in this slot is monstrous (see [CR 701.37b]): "Once a permanent
    /// becomes monstrous, it stays monstrous until it leaves the battlefield." The memo ends
    /// with the object, and a copy effect never copies it (see CR 707.2).
    ///
    /// [CR 701.37b]: https://yawgatog.com/resources/magic-rules/#R70137b
    pub fn is_monstrous(&self, slot: L::Slot) -> bool {
        self.memos.has(Kinds::SOLVED, slot, Memo::Monstrous)
    }

    /// Makes the permanent in this slot monstrous, which it must not be yet.
    ///
    /// # Errors
    ///
    /// If the memo store has no room.
    pub fn make_monstrous(&mut self, slot: L::Slot) -> Result<(), Full> {
        debug_assert!(!self.is_monstrous(slot));
        self.remember(slot, Memo::Monstrous)
    }

    /// The creature that is `player`'s Ring-bearer, if they have one (see [CR 701.54e]):
    /// "...“is your Ring-bearer” means “is on the battlefield under your control and has the
    /// Ring-bearer designation.”" With no Ring-bearer in the game, one AND.
    ///
    /// [CR 701.54e]: https://yawgatog.com/resources/magic-rules/#R70154e
    #[inline]
    pub fn ring_bearer(&self, player: Seat) -> Option<L::Slot> {
        (self.memos.of(Kinds::SOLVED).iter())
            .find(|e| e.memo == Memo::RingBearer(player) && self.controller(e.slot) == player)
            .map(|e| e.slot)
    }

    /// The player whose Ring-bearer designation the creature in `slot` has, whoever controls
    /// it now: the layers compare it with the controller they settled. With no Ring-bearer in
    /// the game, one AND.
    #[inline]
    pub fn ring_bearer_memo(&self, slot: L::Slot) -> Option<Seat> {
        let holder = |memo| {
            if let Memo::RingBearer(player) = memo {
                Some(player)
            } else {
                None
            }
        };
        self.memos.find(Kinds::SOLVED, slot, holder)
    }

    /// Makes the creature in `slot` `player`'s Ring-bearer, and no other creature (see
    /// CR 701.54a). A creature that was already theirs stays so.
    ///
    /// # Errors
    ///
    /// If the memo store has no room.
    #[cold]
    #[inline(never)]
    pub fn set_ring_bearer(&mut self, player: Seat, slot: L::Slot) -> Result<(), Full> {
        let done = self.memos.end(
            |e| !matches!(e.memo, Memo::RingBearer(holder) if holder == player || e.slot == slot),
        );
        self.settle_ended(done);
        self.remember(slot, Memo::RingBearer(player))
    }

    /// Ends the Ring-bearer designation of each creature another player now controls (see
    /// [CR 701.54a]): it is the Ring-bearer "until another creature becomes your Ring-bearer or
    /// another player gains control of it." Regaining control does not make it the Ring-bearer
    /// again. Returns whether one ended, which the layers must read again: a Ring-bearer is
    /// legendary. With no Ring-bearer in the game, one AND.
    ///
    /// [CR 701.54a]: https://yawgatog.com/resources/magic-rules/#R70154a
    pub fn end_lost_ring_bearers(&mut self) -> bool {
        let lost = |s: &Self, e: &super::Remembered<L>| matches!(e.memo, Memo::RingBearer(holder) if s.controller(e.slot) != holder);
        if !self.memos.of(Kinds::SOLVED).iter().any(|e| lost(self, e)) {
            return false;
        }
        // A creature has at most one Ring-bearer memo, so its slot names the memo that ends.
        let lost: super::Bitboard<L::Slot> = (self.memos.entries.as_slice().iter())
            .filter(|e| lost(self, e))
            .map(|e| e.slot)
            .collect();
        let done = self
            .memos
            .end(|e| !(matches!(e.memo, Memo::RingBearer(_)) && lost.contains(e.slot)));
        self.settle_ended(done);
        done.any
    }
}
