//! The facts recorded when a spell becomes cast.
//!
//! Implements: none. Updates cast counts for the rules that read them.

use crate::card::FaceIx;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{Count, State, TurnFlag};
use crate::table::{Capability, GameTable};

/// Updates the facts as the spell becomes cast (see [CR 601.2i](https://yawgatog.com/resources/magic-rules/#R6012i)).
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the announced spell face from its stack entry"
)]
pub(super) fn count_spell<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    controller: Seat,
    card: L::Card,
    face: FaceIx,
) -> Result<(), Full> {
    if t.can(Capability::NoncreatureSpellsCast)
        && !t
            .def(card)
            .face(face)
            .types
            .intersects(beryl_card::Types::CREATURE)
    {
        s.flag_turn(t, TurnFlag::NoncreatureSpellCast, controller);
    }
    s.count(t, Count::SpellsCast, controller)?;
    s.record_spell_cast_game(t, controller)
}
