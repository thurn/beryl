//! The combo shortcut buttons: one for each loop of the viewer's cards that the open priority
//! offers to repeat for them (`DecisionView::combos`), beside the button that passes. Arena has
//! no combo shortcut, so the buttons are the bar's ordinary buttons ("Combo shortcut" under "Not
//! seen in Arena" in `docs/ui-conventions.md`). A player who wants none presses nothing, and the
//! buttons come back at the next priority that offers the combo.

use vellum_messages::Msg;
use vellum_protocol::prompt::{PromptView, Purpose};
use vellum_protocol::protocol::Status;

use super::Message;
use crate::hud::HudIn;
use kit_ui::element::Element;
use kit_ui::widgets::{button, dock_sized};

/// Each combo the open decision offers, by its offer number, with its button's words ("Combo:
/// <card>"). None unless `prompt` is the decision's own priority: the count a `Times` offer asks
/// for stands in the priority's place while it is open, and offers no combo itself.
pub(in crate::prompts) fn offers(prompt: &PromptView, input: &HudIn) -> Vec<(u16, String)> {
    let Some(Status::Deciding { decision }) = input.view.map(|view| &view.status) else {
        return Vec::new();
    };
    if !prompt.is(Purpose::Priority) {
        return Vec::new();
    }
    (decision.combos.iter())
        .map(|offer| {
            let label = input.words.format(&Msg::hud_combo(offer.card.as_str()));
            (offer.offer, label)
        })
        .collect()
}

/// The button that starts the combo numbered `offer`.
pub(super) fn button_for((offer, label): &(u16, String)) -> Element {
    button(label).on_press(Message::Combo(*offer))
}

/// The button that starts the combo numbered `offer`, sized as the desktop dock's buttons are.
pub(super) fn docked(offer: &(u16, String)) -> Element {
    dock_sized(button_for(offer))
}
