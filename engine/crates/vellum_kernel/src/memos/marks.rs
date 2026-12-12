//! A permanent's statuses, a bit each in one memo ([`Memo::Marks`]).
//! Implements: none. Stores statuses for the rules to read.

use super::{Full, Kinds, Layout, Memo, Queue, Seat, State};
use crate::bitboard::Bitboard;

/// Statuses of a permanent, a bit each. A status ends with its object, as every memo does
/// (see CR 400.7), or earlier where the rule that reads it clears it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ObjectMarks(u8);

impl ObjectMarks {
    /// No status.
    pub const NONE: ObjectMarks = ObjectMarks(0);
    /// The permanent doesn't untap during its controller's next untap step, which clears the
    /// mark whether it was tapped or not. Written only in a game with
    /// [`crate::Capability::SkipsUntap`].
    pub const SKIPS_NEXT_UNTAP: ObjectMarks = ObjectMarks(1 << 0);
    /// The creature is renowned (see CR 702.112b), until it leaves the battlefield. The layers
    /// read it. No rule writes it yet.
    pub const RENOWNED: ObjectMarks = ObjectMarks(1 << 1);
    /// The Mount is saddled (see CR 702.171b) until end of turn, when "until end of turn"
    /// effects end. The layers read it. No rule writes it yet.
    pub const SADDLED: ObjectMarks = ObjectMarks(1 << 2);
    /// The permanent with echo owes its echo cost: set as it enters the battlefield or
    /// changes control, only in a game with [`crate::Capability::Echo`], and cleared when its
    /// controller's upkeep ends.
    pub const ECHO_DUE: ObjectMarks = ObjectMarks(1 << 3);
    /// The creature was exerted (see CR 701.43a): it doesn't untap during the next untap step
    /// of the player who exerted it, whose seat [`ObjectMarks::exerted_by`] keeps in the bits
    /// above this one, and that untap step clears the mark whoever controls the creature then.
    /// Written only in a game with [`crate::Capability::AttackChoices`].
    pub const EXERTED: ObjectMarks = ObjectMarks(1 << 4);
    /// The bits of [`ObjectMarks::EXERTED`]'s seat: three, for up to [`Seat::MAX`] players.
    const EXERTER_SHIFT: u8 = 5;
    /// [`ObjectMarks::EXERTED`] with the seat of the player who exerted the creature.
    pub const EXERT: ObjectMarks = ObjectMarks(0b1111 << 4);

    /// The statuses the layers read: renowned and saddled.
    pub const LAYER_INPUTS: ObjectMarks = ObjectMarks::RENOWNED.union(ObjectMarks::SADDLED);

    /// Exerted by `player` ([`ObjectMarks::EXERTED`]).
    #[must_use]
    pub const fn exerted_by(player: Seat) -> ObjectMarks {
        ObjectMarks(ObjectMarks::EXERTED.0 | (player.get() << ObjectMarks::EXERTER_SHIFT))
    }

    /// The player who exerted the creature, if it is exerted ([`ObjectMarks::exerted_by`]).
    #[must_use]
    pub const fn exerter(self) -> Option<Seat> {
        if self.intersects(ObjectMarks::EXERTED) {
            Seat::try_new(self.0 >> ObjectMarks::EXERTER_SHIFT)
        } else {
            None
        }
    }

    /// Whether any status of `other` is here.
    #[must_use]
    pub const fn intersects(self, other: ObjectMarks) -> bool {
        self.0 & other.0 != 0
    }

    /// The bits, for tests and views.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether every status of `other` is here.
    #[must_use]
    pub const fn contains(self, other: ObjectMarks) -> bool {
        self.0 & other.0 == other.0
    }

    /// The statuses of both.
    #[must_use]
    pub const fn union(self, other: ObjectMarks) -> ObjectMarks {
        ObjectMarks(self.0 | other.0)
    }

    /// These statuses without those of `other`.
    #[must_use]
    pub const fn minus(self, other: ObjectMarks) -> ObjectMarks {
        ObjectMarks(self.0 & !other.0)
    }

    /// Whether there is no status.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl<L: Layout> State<L> {
    /// The statuses of the permanent in `slot` ([`Memo::Marks`]). With no marked or
    /// designated permanent in the game, one AND.
    #[inline]
    pub fn marks(&self, slot: L::Slot) -> ObjectMarks {
        let marks = |memo| {
            if let Memo::Marks(marks) = memo {
                Some(marks)
            } else {
                None
            }
        };
        (self.memos.find(Kinds::SOLVED, slot, marks)).unwrap_or(ObjectMarks::NONE)
    }

    /// The objects with every status of `marks`. With no marked or designated permanent in
    /// the game, one AND.
    #[inline]
    pub fn marked(&self, marks: ObjectMarks) -> Bitboard<L::Slot> {
        (self.memos.of(Kinds::SOLVED).iter())
            .filter(|e| matches!(e.memo, Memo::Marks(m) if m.contains(marks)))
            .map(|e| e.slot)
            .collect()
    }

    /// Gives the permanent in `slot` the statuses of `marks` as well as those it has.
    ///
    /// # Errors
    ///
    /// If the permanent had no status and the memo store has no room.
    pub fn mark(&mut self, slot: L::Slot, marks: ObjectMarks) -> Result<(), Full> {
        debug_assert!(!marks.is_empty());
        if self.memos.kinds.0 & Kinds::SOLVED != 0
            && let Some(entry) = (self.memos.entries.as_mut_slice().iter_mut())
                .find(|e| e.slot == slot && matches!(e.memo, Memo::Marks(_)))
        {
            if let Memo::Marks(had) = entry.memo {
                entry.memo = Memo::Marks(had.union(marks));
                // `remember` marks the layers stale for a new memo the layers read. A status
                // added to the memo already here must do the same itself.
                if marks.minus(had).intersects(ObjectMarks::LAYER_INPUTS) {
                    self.flags.derived_dirty = true;
                }
            }
            Ok(())
        } else {
            self.remember(slot, Memo::Marks(marks))
        }
    }

    /// Takes the statuses of `marks` from the permanent in `slot`, ending its memo when it
    /// has none left.
    pub fn unmark(&mut self, slot: L::Slot, marks: ObjectMarks) {
        if self.memos.kinds.0 & Kinds::SOLVED == 0 {
            return;
        }
        let mut emptied = false;
        let mut taken = ObjectMarks::NONE;
        for e in self.memos.entries.as_mut_slice() {
            if e.slot == slot
                && let Memo::Marks(had) = e.memo
            {
                let left = had.minus(marks);
                e.memo = Memo::Marks(left);
                emptied = left.is_empty();
                taken = had.minus(left);
            }
        }
        // The memo ends empty, so ending it no longer tells the layers what it held.
        if taken.intersects(ObjectMarks::LAYER_INPUTS) {
            self.flags.derived_dirty = true;
        }
        if emptied {
            let done = (self.memos)
                .end(|e| !(e.slot == slot && matches!(e.memo, Memo::Marks(m) if m.is_empty())));
            self.settle_ended(done);
        }
    }
}
