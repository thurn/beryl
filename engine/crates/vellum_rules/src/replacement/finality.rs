//! The replacement effect of finality counters ([CR 122.1h]): "One or more finality counters
//! on a permanent create a single replacement effect that stops the permanent from going to the
//! graveyard. That effect is 'If this permanent would be put into a graveyard from the
//! battlefield, exile it instead.'"
//!
//! The counters create the effect, not an ability of the permanent, so a permanent that lost
//! its abilities is exiled all the same. Several finality counters are still one effect, so it
//! applies once, as any other effect does (CR 614.5). It competes with the other replacements
//! of the move as they do (see CR 616.1), in [`super::moving`].
//!
//! Implements: CR 122.1h
//!
//! [CR 122.1h]: https://yawgatog.com/resources/magic-rules/#R1221h

use vellum_kernel::Number as _;

use crate::layout::Layout;
use crate::state::{CounterKind, State, Zone};
use crate::table::{Capability, GameTable};

/// Whether the finality counters of the object in `slot`, which would be put from `from` into
/// `to`, exile it instead: a permanent with a finality counter going from the battlefield to a
/// graveyard. One AND in a game with no card that uses finality or shield counters
/// ([`Capability::CounterReplacements`]).
#[inline]
pub(crate) fn exiles<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    from: Zone,
    to: Zone,
) -> bool {
    t.can(Capability::CounterReplacements)
        && from == Zone::Battlefield
        && to == Zone::Graveyard
        && !s.counters_of(slot, CounterKind::Finality).is_zero()
}
