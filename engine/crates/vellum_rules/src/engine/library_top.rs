//! Looking at the top card of a library any time: before a decision is built, each player a
//! rule change lets look at their library's top card learns it.
//!
//! Implements: none. Keeps a player's knowledge of their library's top card (see CR 401.5).

use crate::bitboard::Bitboard;
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::state::{Pending, RuleKind, State};
use crate::table::GameTable;
use vellum_card::{Governed, PlayerRules};

/// Has each player under a rule change that lets them look at the top card of their library
/// any time ([`PlayerRules::LOOK_AT_TOP_OF_LIBRARY`]) look at it, if they don't know it yet. A
/// look settles the card's identity, so a search's determinization keeps a known top card
/// where it is. Knowledge lasts until the card moves to a hidden zone, as a look's does.
///
/// Not while a spell is being cast or an ability activated, or while a land being played is
/// still entering (see [CR 401.5]): "If the top card of the player's library changes while a
/// spell is being cast, the new top card won't be revealed and can't be looked at until the
/// spell becomes cast ... If the top card of the player's library changes while a player is
/// taking a special action ... the new card won't be revealed and can't be looked at until the
/// player has finished taking that special action." Out of line: only a game whose table has
/// such a rule change comes here.
///
/// [CR 401.5]: https://yawgatog.com/resources/magic-rules/#R4015
#[cold]
#[inline(never)]
pub(super) fn look_at_tops<L: Layout>(s: &mut State<L>, t: &GameTable, sink: &mut Sink<L>) {
    if matches!(
        s.pending(),
        Pending::Casting(_)
            | Pending::EnterPayingLife { .. }
            | Pending::EnterPaying { .. }
            | Pending::EnterChoosing { .. }
    ) {
        return;
    }
    let looking = t.rules_of(RuleKind::Player);
    for player in s.players().in_seat_order() {
        let looks = s.rules_for(player).common(looking).iter().any(|id| {
            matches!(t.rule(id).what, Governed::Player(changes)
                if changes.contains(PlayerRules::LOOK_AT_TOP_OF_LIBRARY))
        });
        let top = s.library_cards_from_top(player).next();
        if let Some(top) = top
            && looks
            && !s.knows(player, top)
        {
            s.look(sink, player, Bitboard::single(top));
        }
    }
}
