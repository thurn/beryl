//! Whether a walk's game shows that a card took part.

use vellum_card::{CardDef, Seat};
use vellum_engine::{Layout, Small};
use vellum_scenario::Live;

/// Whether `def`, or a token it creates, is on the stack of `live`, or one of `def`'s rooms
/// holds a player's venture marker.
///
/// A room ability that is alone on the stack resolves without giving anyone priority, so a
/// walk never sees it on the stack, but the venture marker on its room shows it triggered.
pub(super) fn ours(live: &Live, def: &'static CardDef) -> bool {
    let t = live.table();
    let in_dungeon = |seat: Seat| {
        let number = live.state().dungeon_place(seat).dungeon();
        number != 0
            && t.dungeon::<<Small as Layout>::Card>(number)
                .is_some_and(|(_, d)| std::ptr::eq(d, def))
    };
    in_dungeon(Seat::P0)
        || in_dungeon(Seat::P1)
        || live.state().stack().iter().any(|entry| {
            let of = t.def(entry.card());
            std::ptr::eq(of, def) || def.tokens.iter().any(|&token| std::ptr::eq(of, token))
        })
}
