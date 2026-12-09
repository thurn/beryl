//! The title and remaining amount shown for a prompt.

use game_table::words::Words;
use vellum_messages::Msg;
use vellum_protocol::prompt::{PromptView, ShapeBody};

/// The prompt title with the side and any remaining amount the bar displays.
#[must_use]
pub fn title(prompt: &PromptView, words: &Words, acting_for: bool) -> String {
    let title = words.format(&prompt.title);
    let asks = match (acting_for, title.is_empty()) {
        (false, _) => title,
        (true, true) => words.format(&Msg::hud_for_opponent()),
        (true, false) => words.format(&Msg::hud_for_opponent_asks(prompt.title.clone())),
    };
    match &prompt.body {
        ShapeBody::Pay { cost, left } if super::super::pay::shows_remaining(prompt, cost, left) => {
            format!("{asks} ({})", words.format(left))
        }
        ShapeBody::Divide { left, .. } => format!("{asks} ({left})"),
        _ => asks,
    }
}
