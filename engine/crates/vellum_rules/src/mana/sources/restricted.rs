//! Mana source classes whose mana can be spent only on particular payments.
//!
//! Implements: none. Groups eligible sources for the mana planner.

use super::{CLASS_RESTRICTED, CLASS_RIDER, CLASSES, Class, NO_TWIN, RESTRICTED_RANK};
use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::mana::remembered::{self, Paying};
use crate::state::State;
use crate::table::GameTable;

/// Adds to `classes` a class of its own for each source `player` controls, but those in
/// `exclude`, whose restricted mana `paying` accepts ([`super::remembered`]), and says
/// whether it added one.
#[cold]
#[inline(never)]
pub(super) fn restricted_classes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    restricted_slots: &[L::Slot],
    paying: Paying<L>,
    classes: &mut L::Queue<Class<L>, CLASSES>,
) -> Result<bool, Full> {
    let mut added = false;
    // A `Small` payment holds this many restricted sources, and one more is [`Full`]: the
    // game goes on in a larger layout, whose queue grows.
    let mut found: L::Queue<L::Slot, { remembered::RESTRICTED }> = Default::default();
    for &slot in restricted_slots {
        let Some(r) = remembered::restricted_of_slot(s, t, player, slot, s.derived(slot)) else {
            continue;
        };
        found.push(slot)?;
        if !paying.accepts(t, r.restriction, r.chosen_type) {
            continue;
        }
        let rider = u8::from(t.restriction(r.restriction).rider.is_some()) * CLASS_RIDER;
        // A restricted class is the twin of its source's unrestricted one, if it has one, and the
        // two count their taps together: a stack is never split ([`super::split::twin_count`]).
        let mult = super::split::twin_count(s.multiplicity(r.slot));
        classes.push(Class {
            kinds: r.kinds,
            amount: r.amount,
            rank: RESTRICTED_RANK,
            count: mult,
            members: Bitboard::single(r.slot),
            least: s.definition(r.slot).key(),
            flags: CLASS_RESTRICTED | rider,
            twin: NO_TWIN,
        })?;
        added = true;
    }
    Ok(added)
}
