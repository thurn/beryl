//! The casting options a foretold card may be cast with.
//!
//! Implements: none. Lists the casting options a foretold card's permission allows.

use crate::card::{Castings, Condition, Face};

/// The sets of a face's casting options that a card cast under a foretold permission may use:
/// its foretell cost, with any of its additional costs (see [CR 702.143a]): "They may cast
/// that card after the current turn has ended by paying any foretell cost it has rather than
/// paying that spell's mana cost." Out of line: only a foretold card comes here.
///
/// [CR 702.143a]: https://yawgatog.com/resources/magic-rules/#R702143a
#[cold]
#[inline(never)]
pub(in crate::casting) fn foretold_sets<'a>(
    face: &'a Face,
    meets_condition: impl Fn(&Condition) -> bool + 'a,
) -> Vec<Castings> {
    super::option_sets_for::<false, true>(face, false, || false, meets_condition).collect()
}
