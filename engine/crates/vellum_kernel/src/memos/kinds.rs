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
    // Bit 25 may be shared with the 14th casting kind, and bit 26 with every later one.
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

    /// The memo bits of a list of casting kinds as [`CastingKinds::bits`] gives them: kinds 0
    /// to 7 of the list ([`vellum_card::CastingKind::index`]) at bits 1 to 8, kinds 8 to 12
    /// sharing bits 27 to 31, kind 13 (replicate) sharing bit 25, and every later kind sharing
    /// bit 26 with other memos. Readers match the variant, so a shared bit only makes them look
    /// further.
    const fn of_kind_bits(bits: u32) -> u32 {
        ((bits & 0xff) << 1)
            | (((bits >> 8) & 0x1f) << 27)
            | (((bits >> 13) & 1) << 25)
            | (((bits >> 14 != 0) as u32) << 26)
    }

    /// The memo bits of each alternative code of the first byte of [`CastingKinds`].
    const BY_CODE: [u32; 16] = {
        let mut by_code = [0; 16];
        let mut code: u8 = 0;
        while code < 16 {
            let packed = code << 3;
            if packed <= CastingKinds::MOST_PACKED_WITHOUT_REPLICATE {
                by_code[code as usize] =
                    Kinds::of_kind_bits(CastingKinds::from_packed(packed).bits());
            }
            code += 1;
        }
        by_code
    };

    /// The bits of the kinds of cost in `paid` ([`Kinds::of_kind_bits`]), from its bytes with
    /// one lookup of the alternative's code, since every memo written finds its kinds.
    #[inline]
    pub(super) fn paid(paid: CastingKinds) -> u32 {
        let low = paid.packed();
        let kinds = (u32::from(low & 0b111) << 1)
            | (u32::from(low >> 7) << 25)
            | Kinds::BY_CODE[usize::from((low >> 3) & 0b1111)]
            | (u32::from(paid.has_second_byte()) << 26);
        debug_assert_eq!(kinds, Kinds::of_kind_bits(paid.bits()));
        kinds
    }
}
