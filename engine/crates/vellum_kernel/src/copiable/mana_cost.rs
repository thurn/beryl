//! Whether a copy's exceptions take its mana cost away.
//!
//! Implements: none. Reads the copy exceptions that the parent module's rules define.

use vellum_card::CopyChange;

use super::Copiable;
use crate::layout::Layout;
use crate::table::GameTable;

impl<L: Layout> Copiable<L> {
    /// Whether one of the exceptions says the copy has no mana cost
    /// ([`CopyChange::WithoutManaCost`]), as embalm's and eternalize's tokens are made
    /// ([CR 707.9b]): "The final set of values for that characteristic becomes part of the
    /// copiable values of the copy." Such values have no mana cost, so their mana value is 0
    /// (see CR 202.3a), and a copy of them has none either. For values with no exception, one
    /// test.
    ///
    /// [CR 707.9b]: https://yawgatog.com/resources/magic-rules/#R7079b
    #[inline]
    pub fn lacks_mana_cost(self, t: &GameTable) -> bool {
        self.is_excepted() && self.mana_cost_removed(t)
    }

    /// [`Copiable::lacks_mana_cost`] of values with exceptions.
    #[cold]
    #[inline(never)]
    fn mana_cost_removed(self, t: &GameTable) -> bool {
        (self.additions())
            .flat_map(|addition| addition.changes(t))
            .any(|change| matches!(change, CopyChange::WithoutManaCost))
    }
}
