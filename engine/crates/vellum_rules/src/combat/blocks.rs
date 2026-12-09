//! The events of a complete declaration of blockers: the pairs the trigger matcher reads and
//! the pairs the sink records.
//!
//! Implements: none. The combat module declares the rules of declaring blockers.

use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::{Event, Sink};
use crate::stack::trigger;
use crate::state::State;
use crate::table::GameTable;
use vellum_kernel::bitboard::Bitboard;

/// Sends one pair per blocking creature to the trigger matcher. Per [CR 509.3a], a
/// "blocks" ability "generally triggers only once each combat for that creature, even
/// if it blocks multiple creatures." The sink still records every declared pair.
///
/// [CR 509.3a]: https://yawgatog.com/resources/magic-rules/#R5093a
#[cold]
#[inline(never)]
pub(super) fn match_blocks<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    for i in 0..s.battlefield().len() {
        let slot = s.battlefield()[i];
        if let Some(attacker) = s.object(slot).blocked_attackers().iter().next() {
            let event = Event::Block {
                player: s.controller(slot),
                blocker: s.object_ref(slot),
                attacker: s.object_ref(attacker),
            };
            trigger::match_event(s, t, &event)?;
        }
    }
    Ok(())
}

#[cold]
pub(super) fn note_blocks<L: Layout>(s: &State<L>, sink: &mut Sink<L>) {
    sink.together();
    for &slot in s.battlefield() {
        for attacker in s.object(slot).blocked_attackers().iter() {
            sink.note(Event::Block {
                player: s.controller(slot),
                blocker: s.object_ref(slot),
                attacker: s.object_ref(attacker),
            });
        }
    }
    sink.apart();
}

/// Sends one [`Event::Blocked`] for each blocking pair to the trigger matcher, once the
/// declaration is complete and banding has spread its blocks, ordered by attacker and then
/// by blocker, each in the order they entered the battlefield. The first pair of each attacker
/// and of each blocker is marked, for the abilities that trigger once per creature
/// (see [CR 509.3c]): a "becomes blocked" ability "generally triggers only once each combat for
/// that creature, even if it's blocked by multiple creatures". A creature put onto the battlefield blocking was never
/// declared, so no event names it here (see [CR 509.4]): "A creature put onto the battlefield
/// this way is 'blocking' but, for the purposes of trigger events and effects, it never
/// 'blocked.'" Only a game whose cards listen to these events raises them.
///
/// [CR 509.3c]: https://yawgatog.com/resources/magic-rules/#R5093c
/// [CR 509.4]: https://yawgatog.com/resources/magic-rules/#R5094
#[cold]
#[inline(never)]
pub(super) fn raise_blocked_pairs<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    let mut seen = Bitboard::<L::Slot>::EMPTY;
    for i in 0..s.battlefield().len() {
        let attacker = s.battlefield()[i];
        if !s.object(attacker).is_attacking() {
            continue;
        }
        let mut first_for_attacker = true;
        for j in 0..s.battlefield().len() {
            let blocker = s.battlefield()[j];
            if !s.object(blocker).blocks(attacker) {
                continue;
            }
            let first_for_blocker = !seen.contains(blocker);
            seen.insert(blocker);
            let event = Event::Blocked {
                attacker: s.object_ref(attacker),
                blocker: s.object_ref(blocker),
                first_for_attacker,
                first_for_blocker,
            };
            first_for_attacker = false;
            trigger::match_event(s, t, &event)?;
        }
    }
    Ok(())
}
