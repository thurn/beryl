//! What a target prompt says of the one object picked, before its button confirms it.

use vellum_engine::{Layout, SlotId as _, Zone};
use vellum_messages::Msg;

use crate::prompt::held::Table;
use crate::script::Subject;

/// The question asked before a removal takes the viewer's own permanent (UI Conventions,
/// exception 7), naming the permanent where the viewer knows its name.
pub(super) fn own_target(name: Option<&str>) -> Msg {
    name.map_or_else(Msg::prompt_own_target_unnamed, Msg::prompt_own_target_title)
}

/// The title while a spell among those on the stack is the one picked, naming it where the
/// viewer knows its name.
pub(super) fn aimed(name: Option<&str>) -> Msg {
    name.map_or_else(Msg::prompt_aimed_unnamed, Msg::prompt_aimed_title)
}

/// The targets among `eligible` that have ward and are not the viewer's own (`friendly`):
/// permanents of an opponent with a ward ability, which this target would trigger
/// ([CR 702.21a]: "Ward [cost] means “Whenever this permanent becomes the target of a spell or
/// ability an opponent controls, counter that spell or ability unless that player pays
/// [cost].”"). Arena asks "Are You Sure?" before it takes one (`kQSea5k5YQs 9:41.5`).
///
/// [CR 702.21a]: https://yawgatog.com/resources/magic-rules/#R70221a
pub(super) fn ward_targets<L: Layout>(
    table: &Table<'_, L>,
    eligible: &[Subject],
    friendly: &[Subject],
) -> Vec<Subject> {
    let s = table.shown;
    let ward = |slot: L::Slot| {
        s.object(slot).zone() == Zone::Battlefield
            && (s.abilities(table.t, slot)).any(|(_, ability)| ability.ward_cost().is_some())
    };
    (eligible.iter().copied())
        .filter(|on| !friendly.contains(on))
        .filter(|on| match *on {
            Subject::Object { slot } => L::Slot::from_num(slot.0).is_some_and(ward),
            Subject::Ability { .. } | Subject::Player { .. } => false,
        })
        .collect()
}
