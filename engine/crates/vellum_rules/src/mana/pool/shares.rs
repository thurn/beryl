//! Each source's share of a player's funds, as [`Funds::of`](super::Funds::of) counted it.
//! A payability check that can't use a source (one its cost taps or sacrifices) takes that
//! source's share back out of the whole. Looking the share up here costs far less than
//! working out again what the source makes, and in a game whose cards give mana abilities
//! to many permanents (slivers that all tap for mana) almost every check leaves one out.
//!
//! Implements: none. A record of the funds scan, which implements no rule itself.

use crate::layout::Layout;

/// How many sources' shares are kept. A check that leaves out a source past these works
/// its share out again, as it did before the record was kept.
const KEPT: usize = 16;

/// The kinds of mana each of the first [`KEPT`] permanent sources makes and how many units
/// it adds, as the funds scan added them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shares<L: Layout> {
    kept: [(Option<L::Slot>, u8, L::ManaSupply); KEPT],
    len: u8,
}

impl<L: Layout> Default for Shares<L> {
    fn default() -> Self {
        Self {
            kept: [(None, 0, L::ManaSupply::default()); KEPT],
            len: 0,
        }
    }
}

impl<L: Layout> Shares<L> {
    /// Records that the source in `slot` added `units` units of `kinds`. Past [`KEPT`]
    /// sources, nothing is recorded.
    #[inline]
    pub(super) fn record(&mut self, slot: L::Slot, kinds: u8, units: L::ManaSupply) {
        if let Some(entry) = self.kept.get_mut(usize::from(self.len)) {
            *entry = (Some(slot), kinds, units);
            self.len += 1;
        }
    }

    /// The kinds and units the source in `slot` added, if they were recorded.
    #[inline]
    pub(super) fn of(&self, slot: L::Slot) -> Option<(u8, L::ManaSupply)> {
        self.kept[..usize::from(self.len)]
            .iter()
            .find(|(kept, ..)| *kept == Some(slot))
            .map(|&(_, kinds, units)| (kinds, units))
    }
}
