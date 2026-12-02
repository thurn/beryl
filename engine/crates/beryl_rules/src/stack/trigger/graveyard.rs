//! Whose graveyard a card arrives in or leaves, for the triggers that read it.
//!
//! Implements: none. Reads the players of the graveyard triggers its parent module matches.

use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{ObjectRef, State};

/// The player whose graveyard `object` was put into or, with `leaving`, is leaving, for an
/// ability controlled by `you`: the card's owner (see [CR 404.1]): "Any object that's countered,
/// discarded, destroyed, or sacrificed is put on top of its owner's graveyard". A card leaving
/// is matched before it moves (see CR 603.10a), so it is still in the graveyard.
///
/// In the shared-deck format a card in the shared graveyard has no owner. A card put into it
/// is read for the player who put it there, whom the zone-change pipeline makes its owner while
/// its event is matched ([`crate::replacement::event`]'s shared steps), so an ability that says
/// "your graveyard" triggers once, for that player. A card leaving it leaves every player's
/// graveyard ("Anything referring to 'your' graveyard or library is referencing the shared
/// zone"), so it is read for `you`.
///
/// [CR 404.1]: https://yawgatog.com/resources/magic-rules/#R4041
#[inline]
pub(super) fn owner<L: Layout>(
    s: &State<L>,
    object: ObjectRef<L>,
    you: Seat,
    leaving: bool,
) -> Option<Seat> {
    if leaving && s.shares_zones() {
        return Some(you);
    }
    s.object(object.slot).owner()
}
