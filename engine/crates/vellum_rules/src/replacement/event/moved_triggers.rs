//! Triggers that see a batch of zone changes after it moves.
//!
//! Implements: none. Runs the trigger step of its parent module's move pipeline.

use super::{Event, MoveReasons, PreparedMove};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::stack::trigger;
use vellum_kernel::Number as _;

use crate::state::{CounterKind, ObjectRef, State, Zone};
use crate::table::GameTable;
use crate::zone::Place;
use crate::zones::counters::Together;

/// Matches graveyard arrival abilities that see the whole batch.
#[cold]
#[inline(never)]
pub(super) fn match_moved<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    moves: &[PreparedMove<L>],
    putters: Option<&[(L::Slot, Seat)]>,
) -> Result<(), Full> {
    let entering_graveyard = moves
        .iter()
        .filter_map(|&(slot, from, dest, _, _)| (dest == Zone::Graveyard).then_some((slot, from)));
    trigger::match_batched_graveyard(s, t, &entering_graveyard, putters.unwrap_or_default())
}

/// The zone-change event of `object`, in `slot`, moving from `from` to `to` in a batch moved
/// for `reasons` to `place`.
#[inline]
pub(super) fn zone_change<L: Layout>(
    reasons: MoveReasons<'_, L::Slot>,
    place: Place,
    slot: L::Slot,
    object: ObjectRef<L>,
    from: Zone,
    to: Zone,
    multiplicity: L::Multiplicity,
) -> Event<L> {
    Event::ZoneChange {
        object,
        from,
        to,
        reason: reasons.for_slot(slot),
        // see [CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002): "Public zones
        // are zones in which all players can see the cards' faces" including the stack.
        // Keep the end chosen for a spell, even when the library was empty.
        library_top: match (from, to, place) {
            (Zone::Stack, Zone::Library, Place::Top) => Some(true),
            (Zone::Stack, Zone::Library, Place::Bottom) => Some(false),
            _ => None,
        },
        multiplicity,
    }
}

/// Matches the counters each permanent of the batch entered with as counters put on it (see
/// [CR 122.6]): "an object that's given counters as it enters the battlefield." The
/// permanents entered at once,
/// so a "one or more" ability about several of them triggers once. Out of line: only a game
/// with an ability that listens for counters put comes here.
///
/// [CR 122.6]: https://yawgatog.com/resources/magic-rules/#R1226
#[cold]
#[inline(never)]
pub(super) fn entered_with_counters<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    moves: &[PreparedMove<L>],
) -> Result<(), Full> {
    let mut together = Together::new();
    for &(slot, _, dest, entry, _) in moves {
        if dest != Zone::Battlefield || s.permanent_at(slot).is_none() {
            continue;
        }
        let object = s.object_ref(slot);
        let lore = (!entry.saga_lore.is_zero()).then_some((CounterKind::Lore, entry.saga_lore));
        for (kind, amount) in entry.counters.into_iter().chain(lore) {
            let e = Event::CountersAdded {
                object,
                kind,
                amount,
                amass: false,
            };
            together.matched(s, t, &e)?;
        }
    }
    together.finish(s, t)
}
