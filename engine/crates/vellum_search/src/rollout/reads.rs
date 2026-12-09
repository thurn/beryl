//! Reads of the position for decisions that only some mechanics ask, each out of line so a
//! game without the mechanic pays one AND or nothing for it.

use vellum_engine::{Decision, GameTable, Layout, Observation};

/// Whether the card a miracle question is about could be cast for its miracle cost, as the
/// deciding player, who drew it and knows their own mana, can tell. Out of line: only a game
/// with miracle asks.
#[cold]
#[inline(never)]
pub(super) fn miracle_castable<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
) -> bool {
    d.about
        .sole()
        .is_some_and(|slot| vellum_engine::miracle_payable(obs.shown(), t, d.player, slot))
}

/// The X worth choosing for a spell that reads the colors of mana spent to cast it, as the
/// deciding player, who knows their own mana, can tell ([`vellum_engine::converge_x`]): `None`
/// for any other spell, after one AND in a game without such a spell.
#[inline]
pub(super) fn converge_x<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
) -> Option<u8> {
    if !t.can(vellum_engine::table::Capability::ColorsSpent) {
        return None;
    }
    converge_x_read(t, obs, d)
}

#[cold]
#[inline(never)]
fn converge_x_read<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    d: &Decision<L>,
) -> Option<u8> {
    vellum_engine::converge_x(obs.shown(), t, d.player)
}
