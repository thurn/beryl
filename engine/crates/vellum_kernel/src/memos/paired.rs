//! Creatures paired by soulbond ([`Memo::PairedWith`]).
//! Implements: none. Stores the pairs for the rules to read and end.

use super::{Full, Kinds, Layout, Link, Memo, State};
use crate::layout::{Queue, Table};
use crate::object::{Derived, ObjectRef};

impl<L: Layout> State<L> {
    /// The creature the permanent in `slot` is paired with by soulbond, if it is paired. With
    /// no pair in the game, one AND. It reads the stored layer results, which must be current;
    /// the layers themselves ask [`State::paired_with_in`] with the results so far.
    #[inline]
    pub fn paired_with(&self, slot: L::Slot) -> Option<L::Slot> {
        if self.memos.kinds.0 & Kinds::PUT_WITH == 0 {
            return None;
        }
        let rows = &self.derived.as_slice()[..self.battlefield.len()];
        self.paired_in(slot, rows)
    }

    /// [`State::paired_with`], with each permanent's controller and card types read from
    /// `rows`, the layer results in battlefield order: those the layers have applied so far,
    /// while they apply.
    #[inline]
    pub fn paired_with_in(&self, slot: L::Slot, rows: &[Derived<L>]) -> Option<L::Slot> {
        if self.memos.kinds.0 & Kinds::PUT_WITH == 0 {
            return None;
        }
        self.paired_in(slot, rows)
    }

    /// The rare path of [`State::paired_with_in`], out of line. Each creature of a pair
    /// names the other's current object, and the pair holds only while both are creatures
    /// on the battlefield under one player's control (see CR 702.95e): "A paired creature
    /// becomes unpaired if any of the following occur: another player gains control of it
    /// or the creature it's paired with; it or the creature it's paired with stops being a
    /// creature; or it or the creature it's paired with leaves the battlefield."
    #[cold]
    #[inline(never)]
    fn paired_in(&self, slot: L::Slot, rows: &[Derived<L>]) -> Option<L::Slot> {
        let partner = self.pair_link(slot)?;
        let other = partner.slot;
        let back = self.pair_link(other)?;
        if !partner.is(self.object_ref(other)) || !back.is(self.object_ref(slot)) {
            return None;
        }
        let here = rows.get(self.battlefield_position(slot)?)?;
        let there = rows.get(self.battlefield_position(other)?)?;
        let creature = vellum_card::Types::CREATURE;
        (here.types.contains(creature)
            && there.types.contains(creature)
            && here.controller == there.controller)
            .then_some(other)
    }

    /// The link of the [`Memo::PairedWith`] of the object in `slot`, current or not.
    fn pair_link(&self, slot: L::Slot) -> Option<Link<L>> {
        let link = |memo| {
            if let Memo::PairedWith(link) = memo {
                Some(link)
            } else {
                None
            }
        };
        self.memos.find(Kinds::PUT_WITH, slot, link)
    }

    /// Pairs the two permanents by soulbond, each naming the other's object: the rules have
    /// checked that both are unpaired creatures that one player controls. A memo left from
    /// an earlier pair of either ends first. The layer results are stale.
    ///
    /// # Errors
    ///
    /// If the memo store has no room for the two memos.
    pub fn pair(&mut self, one: ObjectRef<L>, other: ObjectRef<L>) -> Result<(), Full> {
        let (a, b) = (one.slot, other.slot);
        let done = self
            .memos
            .end(|e| !((e.slot == a || e.slot == b) && matches!(e.memo, Memo::PairedWith(_))));
        self.settle_ended(done);
        self.remember(a, Memo::PairedWith(Link::to(other)))?;
        self.remember(b, Memo::PairedWith(Link::to(one)))
    }

    /// Ends the pairing memo of each creature that is no longer paired (see CR 702.95e), so
    /// that a pair broken by a change of control, or by a creature that stopped being one,
    /// does not form again when that change ends: only a soulbond ability pairs creatures.
    /// The layer results must be current. Returns whether any memo ended, which makes them
    /// stale.
    #[cold]
    #[inline(never)]
    pub fn end_broken_pairs(&mut self) -> bool {
        if self.memos.kinds.0 & Kinds::PUT_WITH == 0 {
            return false;
        }
        let rows = &self.derived.as_slice()[..self.battlefield.len()];
        let mut broken = crate::bitboard::Bitboard::<L::Slot>::EMPTY;
        for e in self.memos.of(Kinds::PUT_WITH) {
            if matches!(e.memo, Memo::PairedWith(_)) && self.paired_in(e.slot, rows).is_none() {
                broken.insert(e.slot);
            }
        }
        if broken.is_empty() {
            return false;
        }
        let done = self
            .memos
            .end(|e| !(broken.contains(e.slot) && matches!(e.memo, Memo::PairedWith(_))));
        self.settle_ended(done);
        true
    }
}
