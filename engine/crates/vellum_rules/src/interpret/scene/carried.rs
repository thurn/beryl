//! The objects a delayed triggered ability carried, as its effect names them.
//!
//! Implements: none. Reads what the parent module's rules carried.

use super::Scene;
use crate::bitboard::Bitboard;
use crate::layout::Layout;
use crate::state::Zone;

impl<L: Layout> Scene<'_, L> {
    /// The objects a delayed ability carried that still have the same incarnation.
    /// See CR 603.7c: "if that object is no longer in the zone it's expected to be in at
    /// the time the delayed triggered ability resolves, the ability won't affect it."
    /// The cards a merged or melded permanent became in exile are found together
    /// (see CR 713.8c).
    #[cold]
    #[inline(never)]
    pub(super) fn carried_objects(&self, only_yours: bool) -> Bitboard<L::Slot> {
        let s = self.s;
        let info = self.subject.info;
        let carried = if info.carries_group() {
            s.carried_group(info)
        } else {
            self.triggered_on()
                .map_or(Bitboard::EMPTY, |object| s.exiled_together(object.slot))
        };
        if only_yours {
            carried.filter(|slot| {
                matches!(s.object(slot).zone(), Zone::Battlefield | Zone::Stack)
                    && s.controller_or_owner(slot) == Some(self.you())
            })
        } else {
            carried
        }
    }
}
