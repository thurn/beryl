use super::State;
use crate::manual::order;
use game_table::words::Words;
use kit_base::data::Card;
use kit_ui::element::Element;
use kit_ui::input::Size;
use vellum_protocol::{PlayerView, protocol::ObjectView};

#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    pub view: &'a PlayerView,
    pub window: Size,
    /// The card whose shape the tray's boxes take.
    pub card: Card,
    pub words: &'a Words,
}

pub type ViewKey = (Size, Card, Vec<ObjectView>);
pub(super) fn key(inputs: &Inputs<'_>) -> ViewKey {
    (inputs.window, inputs.card, inputs.view.objects.clone())
}

pub(super) fn render(state: &State, inputs: Inputs<'_>) -> Element {
    order::tray(
        state.as_ref().expect("order tray is open"),
        inputs.view,
        (inputs.window, inputs.card),
        inputs.words,
    )
}
