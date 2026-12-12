//! The life each player lost to the combat damage of one step, which an ability that triggers
//! "whenever a player loses life" sees once for each player.
//!
//! Implements: none. The combat damage module declares the rule of dealing it at once.

use vellum_kernel::Number as _;

use crate::fixed::Full;
use crate::game::life;
use crate::layout::{Layout, PerPlayer, Table};
use crate::replacement::event::EventKind;
use crate::state::{Count, State};
use crate::table::{Capability, GameTable};

/// The life each player had lost this turn before the step's combat damage, in a game with a
/// trigger on losing life, and `None` in any other, which pays one test of its listeners. Such
/// a trigger makes the game count the life lost (`Capability::LifeLost`).
#[inline]
pub(super) fn before<L: Layout>(s: &State<L>, t: &GameTable) -> Option<PerPlayer<L, L::Count>> {
    if t.listens_anywhere().hears(EventKind::LifeLost) {
        Some(before_cold(s, t))
    } else {
        None
    }
}

#[cold]
#[inline(never)]
fn before_cold<L: Layout>(s: &State<L>, t: &GameTable) -> PerPlayer<L, L::Count> {
    debug_assert!(
        t.can(Capability::LifeLost),
        "a life loss trigger counts life lost"
    );
    let mut lost: PerPlayer<L, L::Count> = Table::filled(L::Count::ZERO);
    for player in s.players().in_seat_order() {
        lost[player.index()] = s.counted(Count::LifeLost, player);
    }
    lost
}

/// After the step's combat damage is dealt, matches one life loss for each player who lost life
/// to it, for all of it: the damage is dealt at once (see CR 510.2), so it is one event, however
/// many sources dealt it. In seat order of the player who lost the life.
#[cold]
#[inline(never)]
pub(super) fn announce<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    before: &PerPlayer<L, L::Count>,
) -> Result<(), Full> {
    for player in s.players().in_seat_order() {
        let now = s.counted(Count::LifeLost, player).to_i64();
        let lost = now - before[player.index()].to_i64();
        if lost > 0 {
            life::lost(s, t, player, lost)?;
        }
    }
    Ok(())
}
