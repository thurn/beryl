//! The targeting events raised once a spell or ability on the stack has its targets.
//!
//! Implements: none. Raises the event the trigger module matches (CR 603.2).

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::{Layout, Queue as _};
use crate::replacement::event::Event;
use crate::stack::trigger;
use crate::state::State;
use crate::table::GameTable;

use super::steps::top;

/// Matches the triggers of the objects the spell or ability on top of the stack targets, now
/// that its targets are chosen and it is cast, activated or put on the stack (see [CR 603.2e]):
/// "Some trigger events use the word 'becomes' ... These trigger only at the time the named
/// event happens". Each object once, however many of the targets it is. Asked only in a game
/// whose cards listen to such an event, so others pay one AND.
///
/// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
#[cold]
#[inline(never)]
pub(crate) fn targeted<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    let entry = top(s);
    let controller = entry.controller();
    let spell = entry.spell();
    let objects: Bitboard<L::Slot> = (entry.targets.iter())
        .filter_map(|target| target.as_object())
        .filter(|&object| s.is_current(object))
        .map(|object| object.slot)
        .collect();
    for &slot in s.in_game_order(t, objects)?.iter() {
        let object = s.object_ref(slot);
        trigger::match_event(
            s,
            t,
            &Event::Targeted {
                object,
                controller,
                spell,
            },
        )?;
    }
    Ok(())
}
