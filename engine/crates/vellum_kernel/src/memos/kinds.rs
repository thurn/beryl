//! The index of a Memos store by kind of memo.
//! Implements: none. Indexes the store's entries so a reader of an absent kind stops at once.

use vellum_card::CastingKinds;

#[cfg(doc)]
use super::Memo;

/// The kinds of memo among a store's entries: its index by kind, so that a reader of a kind
/// with nothing live stops at one AND.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Kinds(pub(super) u32);

impl Kinds {
    pub(super) const X: u32 = 1 << 0;
    pub(super) const EXILED_WITH: u32 = 1 << 9;
    pub(super) const EXILED_UNTIL: u32 = 1 << 10;
    pub(super) const CHOSEN: u32 = 1 << 11;
    pub(super) const REALLY: u32 = 1 << 12;
    pub(super) const PUT_WITH: u32 = 1 << 13;
    pub(super) const PHASED_OUT_UNDER: u32 = 1 << 14;
    pub(super) const PART_OF: u32 = 1 << 15;
    pub(super) const FACE_DOWN_UNDER: u32 = 1 << 16;
    pub(super) const MORPHED: u32 = 1 << 17;
    pub(super) const CLASS_LEVEL: u32 = 1 << 18;
    /// Shared by [`Memo::Solved`] and [`Memo::Monstrous`], two designations, and
    /// [`Memo::Marks`], a permanent's statuses.
    pub(super) const SOLVED: u32 = 1 << 19;
    pub(super) const COMBAT_BAND: u32 = 1 << 20;
    pub(super) const PREPARED: u32 = 1 << 21;
    pub(super) const CAST: u32 = 1 << 22;
    pub(super) const EXILED_FROM_PILE: u32 = 1 << 23;
    pub(super) const TURNS_UP: u32 = 1 << 24;
    // Bits 25 and 26 may be shared with the 14th and 15th casting kinds.
    pub(super) const USED_THIS_TURN: u32 = 1 << 25;
    pub(super) const CONTROLLED_BY: u32 = 1 << 26;
    // Bits 27..=31 may be shared with the 9th through 13th casting kinds; readers inspect variants.
    pub(super) const CONVOKED: u32 = 1 << 27;
    pub(super) const MODES: u32 = 1 << 28;
    /// Shared by [`Memo::ColorsSpent`], [`Memo::ManaSpent`], and [`Memo::ColorSpent`].
    pub(super) const MANA_SPENT: u32 = 1 << 29;
    pub(super) const DRAWN: u32 = 1 << 30;
    pub(super) const COST_ATTACKED: u32 = 1 << 31;
    /// The kinds whose memo names a slot ([`Memo::names`]).
    pub(super) const NAMING: u32 = Kinds::EXILED_WITH
        | Kinds::EXILED_UNTIL
        | Kinds::PUT_WITH
        | Kinds::PART_OF
        | Kinds::PREPARED
        | Kinds::EXILED_FROM_PILE
        | Kinds::CONVOKED
        | Kinds::COST_ATTACKED;
    /// The kinds whose memo may end as a new object arrives in the slot it names
    /// ([`State::forget_links_to`]).
    pub(super) const LINKS: u32 = Kinds::EXILED_WITH
        | Kinds::PUT_WITH
        | Kinds::EXILED_UNTIL
        | Kinds::EXILED_FROM_PILE
        | Kinds::CONVOKED
        | Kinds::COST_ATTACKED;

    /// The bits of the kinds of cost in `paid`.
    #[inline]
    pub(super) fn paid(paid: CastingKinds) -> u32 {
        // Cost kinds after the first eight share bits 27..=31, then 25 and 26, with other kinds.
        let [low, high] = paid.bits().to_le_bytes();
        debug_assert!(
            high < 128,
            "the memo index has room for fifteen casting kinds"
        );
        (u32::from(low) << 1) | (u32::from(high & 0x1f) << 27) | (u32::from(high >> 5) << 25)
    }
}
