//! The title and remaining amount shown for a prompt.

use beryl_messages::Msg;
use beryl_protocol::prompt::{PromptView, ShapeBody};
use game_table::words::Words;

/// The prompt title with the side and any remaining amount the bar displays.
#[must_use]
pub fn title(prompt: &PromptView, words: &Words, acting_for: bool) -> String {
    let title = words.format(&prompt.title);
    let asks = match (acting_for, title.is_empty()) {
        (false, _) => title,
        (true, true) => words.format(&Msg::hud_for_opponent()),
        (true, false) => words.format(&for_opponent(&prompt.title)),
    };
    match &prompt.body {
        ShapeBody::Pay { cost, left } if super::super::pay::shows_remaining(prompt, cost, left) => {
            format!("{asks} ({})", words.format(left))
        }
        ShapeBody::Divide { left, .. } => format!("{asks} ({left})"),
        _ => asks,
    }
}

/// What a decision made for the controlled opponent says: "For opponent: " before `asks`.
#[must_use]
pub(super) fn for_opponent(asks: &Msg) -> Msg {
    Msg::hud_for_opponent_asks(asks.clone())
}
