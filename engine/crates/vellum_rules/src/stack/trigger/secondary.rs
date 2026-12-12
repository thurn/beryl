//! The events that trigger matching classifies only in a game whose cards listen to them
//! ([`crate::replacement::event::Listens::SECONDARY`]): a permanent becoming tapped or untapped, a player gaining life and
//! counters put on an object.
//!
//! Implements: none. The trigger module declares the rules of trigger events (CR 603.2).

use super::match_kind;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::{Event, MatchedEvent};
use crate::state::State;
use crate::table::GameTable;

/// Matches `e`, an event [`Event::matched`] classifies as nothing, against the listeners of
/// the kind [`Event::matched_secondary`] classifies it as, if any ability of the game listens
/// to that kind, as [`super::match_event`] matches the events it classifies itself. Out of
/// line: only a game with an ability that listens to one of those kinds calls it.
#[cold]
#[inline(never)]
pub(super) fn secondary<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    e: &Event<L>,
) -> Result<(), Full> {
    if let Some(m) = e.matched_secondary()
        && t.listens_anywhere().hears(m.kind())
    {
        match_kind(s, t, &m)?;
    }
    Ok(())
}

/// Matches `player` losing `amount` life to damage against the "whenever a player loses life"
/// triggers. Damage is not an [`Event::LifeLoss`], so the damage rules call this for the life
/// it made a player lose, in a game whose abilities listen for it.
#[cold]
#[inline(never)]
pub(crate) fn life_lost<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    player: Seat,
    amount: L::Life,
) -> Result<(), Full> {
    match_kind(s, t, &MatchedEvent::LifeLost { player, amount })
}
