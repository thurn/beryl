//! The event a cycling ability raises as it is activated, which "when you cycle this card"
//! and "whenever a player cycles a card" trigger on.
//!
//! Implements: CR 702.29c

use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::Event;
use crate::stack::trigger;
use crate::state::{StackEntry, StackItem, State};
use crate::table::GameTable;

use super::steps::top;

/// Raises [`Event::Cycled`] for the ability on top of the stack, just activated, if it is a
/// cycling ability (typecycling included) whose card was discarded to pay its cost
/// ([CR 702.29c]): "'When you cycle this card' means 'When you discard this card to pay an
/// activation cost of a cycling ability.' These abilities trigger from whatever zone the card
/// winds up in after it's cycled." The event names the card where it is now, in its owner's
/// graveyard or wherever a replacement put it, and the X paid, which the trigger keeps even if
/// the cycling ability is countered. Asked only in a game with a listener for cycling, so
/// others pay one AND.
///
/// [CR 702.29c]: https://yawgatog.com/resources/magic-rules/#R70229c
#[cold]
#[inline(never)]
pub(crate) fn top_cycled<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    match cycled(s, t, top(s)) {
        Some(event) => trigger::match_event(s, t, &event),
        None => Ok(()),
    }
}

/// The [`Event::Cycled`] that activating `entry` raises, if it is a cycling ability of a card.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the activated ability by the card and face its stack entry recorded"
)]
fn cycled<L: Layout>(s: &State<L>, t: &GameTable, entry: &StackEntry<L>) -> Option<Event<L>> {
    let StackItem::Activated { of, .. } = &entry.item else {
        return None;
    };
    let source = of.source?;
    let ability = t.def(of.card).face(of.face).ability(of.ability);
    ability.is_cycling().then(|| Event::Cycled {
        player: of.controller.seat(),
        card: s.object_ref(source.slot),
        x: entry.x,
    })
}
