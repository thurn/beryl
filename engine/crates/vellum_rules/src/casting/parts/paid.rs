//! What an activated ability's cost took, recorded as the cost is paid, and the prompts of
//! saddle's and station's costs.
//!
//! Implements: none. Pays the parts the parent module declares, for effects that read them.

use crate::bitboard::Bitboard;
use crate::card::{CostAction, Purpose};
use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::state::{StackEntry, StackItem, State};
use crate::table::{Capability, GameTable};

/// What a player is asked as they pay a keyword ability's cost whose shape another keyword's
/// shares: saddle's is crew's (see CR 702.171a), and station's (see CR 702.184a) taps one
/// creature, which any other cost would ask as a plain choice.
pub(super) fn keyword_purpose<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> Option<Purpose> {
    let ability = entry.ability_in(t)?;
    if ability.saddle_value().is_some() {
        Some(Purpose::Saddle)
    } else if ability.is_station() {
        Some(Purpose::Station)
    } else {
        None
    }
}

/// Whether `entry` is an activated ability whose effect reads what its cost took
/// ([`vellum_card::Objects::Paid`]), which the card table allows only of an ability whose
/// cost has one chosen part, of one object (`vellum_kernel`'s `payable::keeps_paid_object`).
#[inline]
pub(super) fn keeps_paid<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> bool {
    t.can(Capability::ReadsPaid)
        && matches!(entry.item, StackItem::Activated { .. })
        && entry
            .ability_in(t)
            .is_some_and(vellum_card::Ability::names_paid)
}

/// Records on the ability being activated the one object its cost chose, before the cost
/// does its action to it (see [CR 608.2k]): "If an ability's effect refers to a specific
/// untargeted object that has been previously referred to by that ability's cost or trigger
/// condition, it still affects that object even if the object has changed characteristics."
/// A permanent about to be sacrificed keeps its last-known information, which its effect
/// reads once it is gone (see CR 608.2h).
///
/// [CR 608.2k]: https://yawgatog.com/resources/magic-rules/#R6082k
#[cold]
#[inline(never)]
pub(super) fn record_paid<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    action: CostAction,
    chosen: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let Some(slot) = chosen.sole() else {
        return Ok(());
    };
    if action == CostAction::Sacrifice
        && let Some(permanent) = s.permanent_at(slot)
    {
        crate::continuous::layers::refresh(s, t, sink)?;
        s.record_last_known(permanent)?;
    }
    let object = s.object_ref(slot);
    s.record_paid_object(object);
    Ok(())
}
