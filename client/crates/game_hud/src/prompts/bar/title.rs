//! The title and remaining amount shown for a prompt.

use std::borrow::Cow;

use beryl_protocol::prompt::{PromptView, ShapeBody};

/// The prompt title with the side and any remaining amount the bar displays.
#[must_use]
pub fn title(prompt: &PromptView, acting_for: bool) -> Cow<'_, str> {
    let asks = match (acting_for, prompt.title.is_empty()) {
        (false, _) => Cow::Borrowed(prompt.title.as_str()),
        (true, true) => Cow::Borrowed("For opponent"),
        (true, false) => Cow::Owned(format!("For opponent: {}", prompt.title)),
    };
    match &prompt.body {
        ShapeBody::Pay { cost, left } if super::super::pay::shows_remaining(prompt, cost, left) => {
            Cow::Owned(format!("{asks} ({left})"))
        }
        ShapeBody::Divide { left, .. } => Cow::Owned(format!("{asks} ({left})")),
        _ => asks,
    }
}
