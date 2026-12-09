//! What a target prompt says of the one object picked, before its button confirms it.

use vellum_messages::Msg;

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
