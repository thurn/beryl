//! Whose graveyard a card arrives in or leaves, for the triggers that read it.
//!
//! Implements: none. Reads the players of the graveyard triggers its parent module matches.

use super::subject::MatchSubject;
use crate::card::{Players, Words};
use crate::filter::is_for;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{ObjectRef, State, TriggerInfo};
use vellum_kernel::Number as _;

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

/// Matches a card's arrival in a graveyard. See CR 111.6: "A token isn't a card".
pub(super) fn arrival<L: Layout>(
    s: &State<L>,
    object: ObjectRef<L>,
    whose: &Players,
    subject: &MatchSubject<'_, L>,
    words: impl FnOnce() -> Words,
) -> Option<TriggerInfo<L>> {
    owner(s, object, subject.controller, false)
        .filter(|&player| {
            is_for(whose, player, subject.controller)
                && !s.object(object.slot).is_token()
                && subject.matches(object, words)
        })
        .map(|player| TriggerInfo::new(Some(object), player, L::Count::ZERO))
}
