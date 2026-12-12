//! The order face-down objects are offered as targets in.
//!
//! Implements: none. Orders the targets the parent module offers.

use crate::bitboard::Bitboard;
use crate::card::FaceIx;
use crate::decision::{OPTIONS, Opt};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::state::{StackEntry, State};
use crate::table::{Capability, GameTable};

/// See [CR 708.6]: players distinguish face-down objects by "the order spells were cast"
/// and "the order that face-down permanents entered the battlefield". Keep those orders
/// in the targets so a slot's position never depends on the name on its hidden face.
///
/// [CR 708.6]: https://yawgatog.com/resources/magic-rules/#R7086
pub(super) fn face_down_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    objects: Bitboard<L::Slot>,
) -> Bitboard<L::Slot> {
    if t.can(Capability::Morph) {
        objects.filter(|slot| s.object(slot).face() == FaceIx::DOWN)
    } else {
        Bitboard::EMPTY
    }
}

#[cold]
pub(super) fn ordered_face_down_targets<L: Layout>(
    s: &State<L>,
    down: Bitboard<L::Slot>,
    list: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    for &slot in s.battlefield().iter().filter(|&&slot| down.contains(slot)) {
        list.push(Opt::Object(slot))?;
    }
    for spell in s.stack().iter().filter_map(StackEntry::spell) {
        if down.contains(spell.slot) {
            list.push(Opt::Object(spell.slot))?;
        }
    }
    Ok(())
}
