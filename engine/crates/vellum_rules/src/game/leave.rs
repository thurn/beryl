//! Leaving a game that goes on without the player who left (see [CR 800.4]): "Unlike two-player
//! games, multiplayer games can continue after one or more players have left the game." A
//! player leaves as they lose or concede in such a game (`sba`). A game of two ends instead, and
//! never comes here.
//!
//! What else 800.4 asks of the rest of the engine is where it happens, and reads
//! [`State::has_departures`], which is always false in `Small`:
//!
//! - priority and decisions of a player who left go to the next player in turn order
//!   (`vellum_kernel`'s `State::give_priority` and `State::decider`; CR 800.4a, 800.4h, 800.4j);
//! - the next turn is the next player's still in the game (`State::next_player`; CR 800.4k);
//! - their triggered abilities are never put on the stack (`State::queue_trigger`; CR 800.4d);
//! - control changes and tokens for them, and combat damage to them, do not happen
//!   (`continuous::gain_control`, `zones::tokens`, `combat::damage`; CR 800.4b, 800.4e).
//!
//! [CR 800.4]: https://yawgatog.com/resources/magic-rules/#R8004
//!
//! Implements: CR 800.4

use crate::bitboard::Bitboard;
use crate::casting;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::{self, Entry, Event, LossCause, Reason, Sink};
use crate::state::{StackEntry, State, Zone, ZoneKey};
use crate::table::GameTable;

/// The zones of a player's own that hold the objects they own, besides the stack.
const OWNED: [Zone; 5] = [
    Zone::Library,
    Zone::Hand,
    Zone::Battlefield,
    Zone::Graveyard,
    Zone::Exile,
];

/// `player` leaves the game for `cause`, which goes on without them.
///
/// As [CR 800.4a](https://yawgatog.com/resources/magic-rules/#R8004a) says: "When a player
/// leaves the game, all objects (see rule 109) owned by that player leave the game and any
/// effects which give that player control of any objects or players end. Then, if that player
/// controlled any objects on the stack not represented by cards, those objects cease to exist.
/// Then, if there are any objects still controlled by that player, those objects are exiled.
/// This is not a state-based action. It happens as soon as the player leaves the game. If the
/// player who left the game had priority at the time they left, priority passes to the next
/// player in turn order who's still in the game."
///
/// What leaves the game goes to [`Zone::Nowhere`]. A designation they hold passes on first
/// (`designations::pass_on`). The objects still under their control are those that entered the
/// battlefield or the stack under it: an object they control only by an effect returns to its
/// controller as the effect ends (CR 800.4a's second example, Act of Treason).
#[cold]
#[inline(never)]
pub(crate) fn leave<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    cause: LossCause<L>,
) -> Result<(), Full> {
    sink.push(Event::LeftGame { player, cause });
    crate::game::designations::pass_on(s, t, sink, player)?;
    s.mark_left(player);
    // CR 800.4d: "If a triggered ability that would be controlled by a player who has left the
    // game would be put onto the stack, it isn't put on the stack." That holds for those already
    // waiting and for delayed ones too.
    s.discard_triggers_of(player);
    // All objects owned by that player leave the game: their spells first, then the rest.
    let mut owned = Bitboard::EMPTY;
    for zone in OWNED {
        owned |= s.zone(ZoneKey::Of(player, zone));
    }
    owned |= unstack(s, t, sink, |s, slot| s.object(slot).owner() == Some(player))?;
    event::move_batch(
        s,
        t,
        sink,
        owned,
        Zone::Nowhere,
        Reason::Effect,
        Entry::default(),
    )?;
    // Effects which give that player control of any objects or players end.
    s.end_effects_of_departed(player);
    layers::refresh(s, t, sink)?;
    // Objects on the stack that they control and that aren't cards cease to exist: their
    // abilities. A copy of a spell is theirs to own (see CR 707.10), so it has left already.
    while let Some(place) = s
        .stack()
        .iter()
        .rposition(|entry| entry.spell().is_none() && entry.controller() == player)
    {
        let mut game = crate::game::Game::new(s, t, sink);
        if !crate::actions::counter::counter_ability(&mut game, place) {
            break;
        }
    }
    // The objects still controlled by them are exiled: spells they cast from another player's
    // cards, and permanents that entered under their control.
    let theirs = unstack(s, t, sink, |s, slot| s.controller(slot) == player)?;
    let battlefield = s.battlefield();
    let entered: Bitboard<L::Slot> = (0..battlefield.len())
        .filter(|&at| s.base_controller_at(at) == player)
        .map(|at| s.battlefield()[at])
        .collect();
    let exiled = theirs | entered;
    event::move_batch(
        s,
        t,
        sink,
        exiled,
        Zone::Exile,
        Reason::Effect,
        Entry::default(),
    )?;
    layers::refresh(s, t, sink)?;
    // If they had priority, the next player in turn order still in the game gets it.
    if s.turn().priority() == player {
        s.give_priority(player);
    }
    Ok(())
}

/// Takes each spell on the stack that `of` accepts off it, for its card to be moved elsewhere,
/// and returns their slots.
fn unstack<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    of: impl Fn(&State<L>, L::Slot) -> bool,
) -> Result<Bitboard<L::Slot>, Full> {
    let mut taken = Bitboard::EMPTY;
    while let Some(spell) = (s.stack().iter())
        .filter_map(StackEntry::spell)
        .find(|spell| !taken.contains(spell.slot) && of(s, spell.slot))
    {
        taken.insert(spell.slot);
        if let Some(spell) = s.spell(spell) {
            casting::unstack(s, t, sink, spell, Zone::Nowhere)?;
        }
    }
    Ok(taken)
}
