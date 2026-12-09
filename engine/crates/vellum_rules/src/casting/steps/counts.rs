//! The facts recorded, and the targeting events raised, when a spell becomes cast.
//!
//! Implements: none. Updates cast counts for the rules that read them.

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::{Layout, Queue as _};
use crate::replacement::event::Event;
use crate::stack::trigger;
use crate::state::{Count, StackItem, State, TurnFlag};
use crate::table::{Capability, GameTable};

use super::top;

/// Updates the facts as the spell becomes cast (see [CR 601.2i](https://yawgatog.com/resources/magic-rules/#R6012i)).
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the announced spell face from its stack entry"
)]
pub(super) fn count_spell<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    let StackItem::Spell {
        controller,
        card,
        face,
        object,
        ..
    } = top(s).item
    else {
        return Ok(());
    };
    if t.can(Capability::NoncreatureSpellsCast)
        && !t
            .def(card)
            .face(face)
            .types
            .intersects(vellum_card::Types::CREATURE)
    {
        s.flag_turn(t, TurnFlag::NoncreatureSpellCast, controller);
    }
    s.count(t, Count::SpellsCast, controller)?;
    s.record_spell_cast_game(t, controller)?;
    if t.can(Capability::SpellColorsCast) {
        s.note_colors_cast(t, controller, s.colors(t, object.slot));
    }
    Ok(())
}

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

/// The number of other spells cast before the spell just cast this turn, by every player, which
/// a "when you cast" ability keeps as it triggers, for storm (see [CR 702.40a]): "copy it for each
/// other spell that was cast before it this turn." The spell itself was counted as it became
/// cast, before its Cast event. Zero in a game that keeps no count of spells cast.
///
/// [CR 702.40a]: https://yawgatog.com/resources/magic-rules/#R70240a
pub(crate) fn cast_before<L: Layout>(s: &State<L>) -> Result<L::Count, Full> {
    use vellum_kernel::Number as _;
    let mut total = 0_i64;
    for p in s.players().in_seat_order() {
        total += s.counted(Count::SpellsCast, p).to_i64();
    }
    L::Count::try_from_i64((total - 1).max(0)).ok_or(Full::here())
}
