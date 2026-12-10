//! Where a card goes in a library it is put into: on top, at the bottom, or under some
//! number of cards from the top.
//!
//! Implements: none. The rules that name a place in a library belong to the rules crate.

use crate::fixed::Full;
use crate::ids::SlotId;
use crate::layout::Piles;
use crate::zone::Place;

/// Where `place` is in a library of `len` cards.
#[inline]
fn library_index(len: usize, place: Place) -> usize {
    match place {
        Place::Top => len,
        Place::Bottom => 0,
        // Putting a card under more cards than the zone holds places it at the bottom (index 0).
        Place::UnderTop(n) => len.saturating_sub(usize::from(n)),
    }
}

#[inline]
pub(super) fn place_in_library<S: SlotId>(
    piles: &mut impl Piles<S>,
    list: usize,
    slot: S,
    place: Place,
) -> Result<(), Full> {
    match place {
        Place::Top => piles.push(list, slot),
        Place::Bottom | Place::UnderTop(_) => {
            piles.insert(list, library_index(piles.list(list).len(), place), slot)
        }
    }
}

pub(super) fn place_in_shared_library<S: SlotId>(
    piles: &mut impl Piles<S>,
    slot: S,
    place: Place,
) -> Result<(), Full> {
    piles.insert_shared(library_index(piles.list(0).len(), place), slot)
}
