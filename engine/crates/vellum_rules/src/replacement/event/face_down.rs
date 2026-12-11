//! What a face-down spell passes on to the permanent it becomes as it resolves.
//!
//! Implements: none. Runs a step of its parent module's move pipeline.

use crate::fixed::Full;
use crate::layout::Layout;
use crate::state::{Memo, State};

/// What a face-down spell passes on to the permanent it becomes as it resolves, read before
/// it moves, which ends the spell's own memos.
#[derive(Clone, Copy)]
pub(super) struct FaceDown {
    turns_up: bool,
}

/// [`FaceDown`] of the face-down spell in `slot`.
pub(super) fn face_down<L: Layout>(s: &State<L>, slot: L::Slot) -> FaceDown {
    FaceDown {
        turns_up: s.turns_up_when_used(slot),
    }
}

impl FaceDown {
    /// Has the permanent in `slot` remember that it was a face-down spell, and that it is
    /// turned face up as it is used if the spell was.
    pub(super) fn remember<L: Layout>(self, s: &mut State<L>, slot: L::Slot) -> Result<(), Full> {
        s.remember(slot, Memo::Morphed)?;
        if self.turns_up {
            s.remember(slot, Memo::TurnsUpWhenUsed)?;
        }
        Ok(())
    }
}
