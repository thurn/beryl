//! What a spell on the stack remembers of how it was cast: its modes and the colors of mana
//! spent on it.
//! Implements: none. Stores facts about a spell for its effect to read as it resolves.

use beryl_card::ModePicks;

use super::{Kinds, Layout, Memo, State};
use crate::fixed::Full;
use crate::layout::Queue;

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
            .find(Kinds::COLORS_SPENT, slot, colors)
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
}
