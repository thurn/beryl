use super::State;
use crate::manual::palette;
use game_table::words::Words;
use kit_base::data::flat::Palette;
use kit_ui::element::Element;
use kit_ui::{
    input::Size,
    widgets::{FieldState, Fields},
};

#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    pub fields: &'a Fields,
    pub window: Size,
    pub metrics: Palette,
    pub words: &'a Words,
}

pub type ViewKey = (Size, Palette, FieldState);
pub(super) fn key(inputs: &Inputs<'_>) -> ViewKey {
    (
        inputs.window,
        inputs.metrics,
        inputs.fields.get(&palette::field_name(inputs.words)),
    )
}

pub(super) fn render(state: &State, inputs: Inputs<'_>) -> Element {
    palette::panel(
        state.as_ref().expect("command list is open"),
        inputs.fields,
        inputs.window,
        inputs.metrics,
        inputs.words,
    )
}
