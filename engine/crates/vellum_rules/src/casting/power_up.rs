//! Power-up's cost reduction: a power-up ability of a permanent that entered this turn costs
//! less by the permanent's mana cost.
//!
//! Implements: CR 702.193
//!
//! Per [CR 702.193a], "'Power-up — [Cost]: [Effect]' means '[Cost]: [Effect]. If this
//! permanent entered this turn, this ability's cost is reduced by this permanent's mana cost.
//! Activate this ability only once.'" The once-only limit is checked with the others as the
//! activation is offered (`legal::activation`). Per [CR 702.193b], "Generic mana in the
//! permanent's mana cost reduces generic mana in the cost to activate its power-up ability.
//! Colored and colorless mana in the permanent's mana cost reduces mana of the same type, and
//! any excess reduces that much generic mana." [`ManaCost::reduced_by`] does that.
//!
//! The reduction is found again each time the cost is read, rather than locked in as the
//! activation begins (see CR 601.2f): the permanent is on the battlefield throughout, as
//! nothing a power-up ability costs moves it, and neither whether it entered this turn nor its
//! mana cost changes while the cost is paid.
//!
//! [CR 702.193a]: https://yawgatog.com/resources/magic-rules/#R702193a
//! [CR 702.193b]: https://yawgatog.com/resources/magic-rules/#R702193b

use crate::card::{Ability, Limit, ManaCost};
use crate::layout::Layout;
use crate::state::{State, Tracker};
use crate::table::GameTable;

/// The mana `ability` of the object in `slot` costs to activate: its printed mana cost, less the
/// object's mana cost if it is a power-up ability and the object entered the battlefield this
/// turn. Read only in a game with `Capability::AbilityCostReduction`.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "whether the permanent has a mana cost at all is its face up's"
)]
pub(super) fn powered_up<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: &Ability,
    printed: ManaCost,
) -> ManaCost {
    if ability.limit() != Limit::PowerUp || !s.tracked(Tracker::EnteredThisTurn, slot) {
        return printed;
    }
    // A face-down permanent has no mana cost (see CR 708.2a).
    if !s.definition(slot).face(t).has_mana_cost {
        return printed;
    }
    printed.reduced_by(&s.copiable(slot).mana_cost(t))
}
