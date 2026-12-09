//! Where the cards chosen toward a cost from a graveyard got to (CR 601.2h).

use crate::layout::Layout;
use crate::state::PayingObjects;

/// The position above the last graveyard card chosen toward a cost
/// ([CR 601.2h]): "The player pays the total cost." The byte cursor caches the position
/// for ordinary graveyards. At its limit, recover the position from the chosen cards,
/// which remain in the graveyard until the cost is fully paid.
///
/// [CR 601.2h]: https://yawgatog.com/resources/magic-rules/#R6012h
pub(in crate::casting) fn graveyard_start<L: Layout>(
    graveyard: &[L::Slot],
    paying: &PayingObjects<L>,
) -> usize {
    if paying.graveyard_from == u8::MAX {
        graveyard
            .iter()
            .rposition(|&slot| paying.chosen.contains(slot))
            .map_or(0, |last| last + 1)
    } else {
        usize::from(paying.graveyard_from)
    }
}

/// Records a card chosen for one payment. Graveyard picks are bottom first
/// ([`graveyard_start`]), so the next pick starts above this one.
pub(in crate::casting) fn remember_cost_pick<L: Layout>(
    graveyard: &[L::Slot],
    paying: &mut PayingObjects<L>,
    slot: L::Slot,
) {
    if let Some(i) = graveyard.iter().position(|&card| card == slot) {
        paying.graveyard_from = u8::try_from(i + 1).unwrap_or(u8::MAX);
    }
    paying.chosen.insert(slot);
}

#[cfg(test)]
mod tests {
    use vellum_kernel::ids::{LargeSlot, SlotId};

    use super::{PayingObjects, graveyard_start, remember_cost_pick};
    use crate::layout::Large;

    #[test]
    fn graveyard_cursor_reaches_above_the_byte_limit() {
        let graveyard: Vec<_> = (0..300).map(LargeSlot::from_index).collect();
        let mut paying = PayingObjects::<Large>::start(0, 3);
        assert_eq!(graveyard_start(&graveyard, &paying), 0);
        for index in [254, 255, 276] {
            remember_cost_pick(&graveyard, &mut paying, graveyard[index]);
            assert_eq!(graveyard_start(&graveyard, &paying), index + 1);
        }
    }
}
