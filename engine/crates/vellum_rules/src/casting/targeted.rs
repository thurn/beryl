//! The targeting events raised as a spell or ability gets its targets, and the crime its
//! controller commits by targeting what is an opponent's.
//!
//! Implements: CR 700.13

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue as _};
use crate::replacement::event::Event;
use crate::stack::trigger;
use crate::state::{AbilityTarget, StackEntry, State, Zone};
use crate::table::GameTable;

use super::steps::top;

/// Matches the triggers of the objects the spell or ability on top of the stack targets, now
/// that its targets are chosen and it is cast, activated or put on the stack. Asked only in a
/// game whose cards listen to such an event, so others pay one AND.
#[cold]
#[inline(never)]
pub(crate) fn top_targeted<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    let entry = top(s);
    let objects: Bitboard<L::Slot> = (entry.targets.iter())
        .filter_map(|target| target.as_object())
        .filter(|&object| s.is_current(object))
        .map(|object| object.slot)
        .collect();
    targeted(s, t, s.stack().len() - 1, objects)
}

/// Matches the triggers of `objects`, which the spell or ability at `place` on the stack,
/// counted from the bottom, has just made its targets (see [CR 603.2e]): "Some trigger events
/// use the word 'becomes' ... These trigger only at the time the named event happens". Each
/// object once, however many of the targets it is.
///
/// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
#[cold]
#[inline(never)]
pub(crate) fn targeted<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    place: usize,
    objects: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let entry = &s.stack()[place];
    let controller = entry.controller();
    let spell = entry.spell();
    let place = L::Index::try_from(place).map_err(|_| Full::here())?;
    for &slot in s.in_game_order(t, objects)?.iter() {
        let object = s.object_ref(slot);
        trigger::match_event(
            s,
            t,
            &Event::Targeted {
                object,
                controller,
                spell,
                place,
            },
        )?;
    }
    Ok(())
}

/// Raises [`Event::Crime`] if the spell or ability on top of the stack, now cast, activated or
/// put on the stack with its targets chosen, commits a crime ([`crime`]). Asked only in a game
/// whose cards listen to crimes, so others pay one AND. A copy is neither cast nor activated
/// nor put on the stack as a triggered ability, so the copy path never asks.
#[cold]
#[inline(never)]
pub(crate) fn top_crime<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    match crime(s, top(s)) {
        Some(player) => trigger::match_event(s, t, &Event::Crime { player }),
        None => Ok(()),
    }
}

/// The player who commits a crime with `entry`, its controller, if any of its targets is
/// theirs to count ([CR 700.13]): "A player commits a crime as that player casts a spell,
/// activates an ability, or puts a triggered ability on the stack and that spell or ability
/// targets at least one opponent; at least one permanent, spell, or ability an opponent
/// controls; and/or at least one card in an opponent's graveyard." One crime however many such
/// targets it has. A card in a graveyard that no player owns, in a shared graveyard, is in
/// every player's graveyard, and so in an opponent's.
///
/// [CR 700.13]: https://yawgatog.com/resources/magic-rules/#R70013
pub(crate) fn crime<L: Layout>(s: &State<L>, entry: &StackEntry<L>) -> Option<Seat> {
    let criminal = entry.controller();
    let opponents = s.opponents_of(criminal);
    let opposing = |seat: Option<Seat>| seat.is_none_or(|seat| opponents.contains(seat));
    entry
        .targets
        .iter()
        .any(|target| {
            if let Some(player) = target.as_player() {
                return opponents.contains(player);
            }
            if let Some(AbilityTarget::At(place)) = target.as_ability() {
                return (s.stack().get(place))
                    .is_some_and(|ability| opponents.contains(ability.controller()));
            }
            let Some(object) = target.as_object().filter(|&object| s.is_current(object)) else {
                return false;
            };
            match s.object(object.slot).zone() {
                Zone::Battlefield | Zone::Stack => (s.controller_or_owner(object.slot))
                    .is_some_and(|controller| opponents.contains(controller)),
                Zone::Graveyard => opposing(s.object(object.slot).owner()),
                Zone::Library
                | Zone::Hand
                | Zone::Exile
                | Zone::Command
                | Zone::Nowhere
                | Zone::Merged => false,
            }
        })
        .then_some(criminal)
}
