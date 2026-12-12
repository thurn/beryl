//! The modes chosen for a modal spell or activated ability on the stack.
//!
//! Implements: none. Stores the modes CR 700.2a has chosen, which the rules choose.

use vellum_card::ModePicks;

use super::{StackEntry, StackItem};
use crate::fixed::Full;
use crate::layout::Layout;
use crate::memos::Memo;
use crate::state::State;

/// Hashes as the derived hash did before an activated ability had modes and a paid object,
/// and an activated ability's modes only when some were chosen and its paid object only when
/// it has one: a game with neither hashes as it did (`vellum_bench` pins the hashes of its corpus).
impl<L: Layout> std::hash::Hash for StackItem<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        std::mem::discriminant(self).hash(h);
        match self {
            StackItem::Spell {
                object,
                controller,
                card,
                face,
                costs,
            } => {
                object.hash(h);
                controller.hash(h);
                card.hash(h);
                face.hash(h);
                costs.hash(h);
            }
            StackItem::Activated { of, modes, paid } => {
                of.hash(h);
                if !modes.is_empty() {
                    modes.hash(h);
                }
                // What a cost took, only where an ability's effect reads it.
                if let Some(paid) = paid {
                    paid.hash(h);
                }
            }
            StackItem::Triggered { of, info } => {
                of.hash(h);
                info.hash(h);
            }
        }
    }
}

impl<L: Layout> State<L> {
    /// The modes chosen for the spell or activated ability of `entry`: a spell's object
    /// remembers them, and an activated ability's entry holds them. None for one that is not
    /// modal, or whose modes are not chosen yet.
    pub fn entry_modes(&self, entry: &StackEntry<L>) -> ModePicks {
        match entry.item {
            StackItem::Spell { object, .. } => self.spell_modes(object.slot),
            StackItem::Activated { modes, .. } => modes,
            StackItem::Triggered { .. } => ModePicks::default(),
        }
    }

    /// Records the modes chosen for the spell or activated ability being cast or activated,
    /// the top of the stack.
    pub fn choose_modes(&mut self, picks: ModePicks) -> Result<(), Full> {
        match &mut self.casting_mut().item {
            StackItem::Spell { object, .. } => {
                let slot = object.slot;
                self.remember(slot, Memo::Modes(picks))
            }
            StackItem::Activated { modes, .. } => {
                *modes = picks;
                Ok(())
            }
            StackItem::Triggered { .. } => unreachable!("a triggered ability's modes"),
        }
    }
}
