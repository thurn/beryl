//! What a spell on the stack remembers of how it was cast: its modes and the colors of mana
//! spent on it.
//! Implements: none. Stores facts about a spell for its effect to read as it resolves.

use vellum_card::{ManaColor, ModePicks, Seat};

use super::{Kinds, Layout, Memo, State, Zone};
use crate::fixed::Full;
use crate::layout::{Number, Queue, UnsignedNumber};

impl<L: Layout> State<L> {
    /// The modes a spell in `slot` was cast or copied with (see CR 601.2b and see CR 707.10).
    pub fn spell_modes(&self, slot: L::Slot) -> ModePicks {
        let modes = |memo| {
            if let Memo::Modes(picks) = memo {
                Some(picks)
            } else {
                None
            }
        };
        self.memos
            .find(Kinds::MODES, slot, modes)
            .unwrap_or_default()
    }

    /// The zone the spell in `slot` was cast from ([`Memo::CastFrom`]; see CR 601.2a), kept only
    /// for a spell whose face asks, as rebound's "if this spell was cast from your hand" does.
    /// None for a copy, which was not cast (see CR 707.10), and for a spell that keeps none.
    pub fn cast_from(&self, slot: L::Slot) -> Option<Zone> {
        let zone = |memo| {
            if let Memo::CastFrom(zone) = memo {
                Some(zone)
            } else {
                None
            }
        };
        self.memos.find(Kinds::CAST, slot, zone)
    }

    /// The number of times the multikicker cost of the spell in `slot` was paid, or of the
    /// spell that became the permanent in `slot` ([`Memo::Kicked`]; see CR 702.33c); 0 without
    /// one. A copy of the spell keeps the count (see CR 707.10).
    pub fn times_kicked(&self, slot: L::Slot) -> L::Count {
        let kicked = |memo| {
            if let Memo::Kicked(times) = memo {
                Some(times)
            } else {
                None
            }
        };
        self.memos
            .find(Kinds::X, slot, kicked)
            .unwrap_or(L::Count::ZERO)
    }

    /// The opponent promised the gift of the spell in `slot`, or of the spell that became the
    /// permanent in `slot` ([`Memo::GiftTo`]; see CR 702.174a). None where no gift was
    /// promised, as for a permanent put onto the battlefield without being cast.
    pub fn gift_to(&self, slot: L::Slot) -> Option<Seat> {
        let gift = |memo| {
            if let Memo::GiftTo(player) = memo {
                Some(player)
            } else {
                None
            }
        };
        self.memos.find(Kinds::CONTROLLED_BY, slot, gift)
    }

    /// The colors of mana spent to cast the spell in `slot` ([`Memo::ColorsSpent`]), a bit per
    /// color; 0 for a copy, which was not cast (see CR 707.10). With no spell in the game that
    /// remembers them, one AND.
    #[inline]
    pub fn colors_spent(&self, slot: L::Slot) -> u8 {
        let colors = |memo| {
            if let Memo::ColorsSpent(colors) = memo {
                Some(colors)
            } else {
                None
            }
        };
        self.memos
            .find(Kinds::MANA_SPENT, slot, colors)
            .unwrap_or(0)
    }

    /// Adds `colors`, a bit per color of mana just spent paying for the spell in `slot`, to
    /// those it remembers ([`Memo::ColorsSpent`]): a manual payment spends one mana at a time.
    ///
    /// # Errors
    ///
    /// If the memo store has no room.
    #[cold]
    #[inline(never)]
    pub fn add_colors_spent(&mut self, slot: L::Slot, colors: u8) -> Result<(), Full> {
        if colors == 0 {
            return Ok(());
        }
        let had = self.colors_spent(slot);
        if had == 0 {
            return self.remember(slot, Memo::ColorsSpent(colors));
        }
        for e in self.memos.entries.as_mut_slice() {
            if e.slot == slot && matches!(e.memo, Memo::ColorsSpent(_)) {
                e.memo = Memo::ColorsSpent(had | colors);
            }
        }
        Ok(())
    }

    /// The total amount of mana spent to cast the spell in `slot`, or the spell that became
    /// the permanent in `slot` ([`Memo::ManaSpent`]); 0 for a copy (see CR 707.10) or a spell
    /// cast without spending mana. With no spell or permanent remembering mana spent, one AND.
    #[inline]
    pub fn mana_spent(&self, slot: L::Slot) -> u32 {
        let spent = |memo: Memo<L>| {
            if let Memo::ManaSpent(total) = memo {
                Some(total.to_u32_saturating())
            } else {
                None
            }
        };
        self.memos.find(Kinds::MANA_SPENT, slot, spent).unwrap_or(0)
    }

    /// The amount of mana of `color` spent to cast the spell in `slot`, or the spell that
    /// became the permanent in `slot` ([`Memo::ColorSpent`]); 0 if none was spent or for a
    /// copy. With no spell or permanent remembering mana spent, one AND.
    #[inline]
    pub fn color_spent(&self, slot: L::Slot, color: ManaColor) -> u32 {
        let spent = |memo: Memo<L>| {
            if let Memo::ColorSpent(c, count) = memo
                && c == color
            {
                Some(count.to_u32_saturating())
            } else {
                None
            }
        };
        self.memos.find(Kinds::MANA_SPENT, slot, spent).unwrap_or(0)
    }

    /// Adds `total` to the total mana remembered as spent to cast `slot`
    /// ([`Memo::ManaSpent`]): accumulates across manual one-at-a-time payments, and writes
    /// nothing when `total == 0`.
    ///
    /// # Errors
    ///
    /// If the memo store has no room, or the accumulated total exceeds `u32::MAX` or `L::Count`.
    #[cold]
    #[inline(never)]
    pub fn add_mana_spent(&mut self, slot: L::Slot, total: u32) -> Result<(), Full> {
        if total == 0 {
            return Ok(());
        }
        let had = self.mana_spent(slot);
        let sum = had.checked_add(total).ok_or(Full::here())?;
        let count = L::Count::try_from_u64(u64::from(sum)).ok_or(Full::here())?;
        if had == 0 {
            return self.remember(slot, Memo::ManaSpent(count));
        }
        for e in self.memos.entries.as_mut_slice() {
            if e.slot == slot && matches!(e.memo, Memo::ManaSpent(_)) {
                e.memo = Memo::ManaSpent(count);
            }
        }
        Ok(())
    }

    /// Adds `count` to the mana of `color` remembered as spent to cast `slot`
    /// ([`Memo::ColorSpent`]): accumulates across manual one-at-a-time payments, and writes
    /// nothing when `count == 0`.
    ///
    /// # Errors
    ///
    /// If the memo store has no room, or the accumulated count exceeds `u32::MAX` or `L::Count`.
    #[cold]
    #[inline(never)]
    pub fn add_color_spent(
        &mut self,
        slot: L::Slot,
        color: ManaColor,
        count: u32,
    ) -> Result<(), Full> {
        if count == 0 {
            return Ok(());
        }
        let had = self.color_spent(slot, color);
        let sum = had.checked_add(count).ok_or(Full::here())?;
        let stored = L::Count::try_from_u64(u64::from(sum)).ok_or(Full::here())?;
        if had == 0 {
            return self.remember(slot, Memo::ColorSpent(color, stored));
        }
        for e in self.memos.entries.as_mut_slice() {
            if e.slot == slot
                && let Memo::ColorSpent(c, _) = e.memo
                && c == color
            {
                e.memo = Memo::ColorSpent(color, stored);
            }
        }
        Ok(())
    }
}
