//! The batch of combat damage that one player's creatures dealt to one player, which an
//! ability that triggers "whenever one or more creatures deal combat damage to a player" sees
//! once.
//!
//! Implements: none. The combat damage module declares the rule of dealing it at once.

use crate::bitboard::Bitboard;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, PerPlayer};
use crate::replacement::event::{Event, Sink};
use crate::stack::trigger;
use crate::state::State;
use crate::table::GameTable;

/// After the combat damage of a step is dealt, offers each batch to the triggers: the
/// creatures of one controller that dealt combat damage to one player, by `dealt_to`, which
/// holds by player the creatures that dealt them combat damage (see CR 510.2: "all combat
/// damage that's been assigned is dealt simultaneously"). In seat order of the player dealt
/// damage, then of the controller, the order the events of one happening are written in.
/// Only trigger matching reads the events, so the sink never sees them.
#[cold]
#[inline(never)]
pub(super) fn announce<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    dealt_to: &PerPlayer<L, Bitboard<L::Slot>>,
) -> Result<(), Full> {
    // A controller is read from the layer results, which the damage may have left stale.
    layers::refresh(s, t, sink)?;
    for player in s.players().in_seat_order() {
        let sources = dealt_to[player.index()];
        if sources.is_empty() {
            continue;
        }
        for controller in s.players().in_seat_order() {
            let theirs = sources.filter(|slot| controlled_by(s, slot, controller));
            if theirs.is_empty() {
                continue;
            }
            let batch = Event::CombatDamageBatch {
                controller,
                player,
                sources: theirs,
            };
            trigger::match_event(s, t, &batch)?;
        }
    }
    Ok(())
}

/// Whether `controller` controls the creature in `slot`, or controlled it last if it has
/// left the battlefield since it dealt the damage.
fn controlled_by<L: Layout>(s: &State<L>, slot: L::Slot, controller: Seat) -> bool {
    s.controller_or_owner(slot) == Some(controller)
}
