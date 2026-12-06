//! The desktop question dock, sized and placed in Beryl web's stage coordinates.

use super::captioned_dock;
use crate::hud::players::face_centre;
use beryl_protocol::prompt::PromptView;
use beryl_protocol::protocol::Side;
use game_table::profiles::Profile;
use game_table::words::Words;
use kit_base::data::profiles::{Piece, SlotName};
use kit_base::tokens::{color, shadow, size, space, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{Element, TextAlign, text};
use kit_ui::layout::{DOCK_BOTTOM, DOCK_RIGHT};

/// The question wraps above the standard-width dock. Long questions extend to its left.
pub(super) fn question_title(asks: &str, title_length: usize) -> Element {
    // PromptBar.tsx uses the length of the session's title to choose the narrowly spaced type.
    let (style, extension) = if title_length > 40 {
        (
            type_style::LONG_QUESTION_TITLE,
            size::LONG_QUESTION_EXTENSION,
        )
    } else {
        (type_style::TITLE, 0.0)
    };
    text(asks)
        .style(style)
        .width(size::BUTTON_WIDTH + extension)
        .text_align(TextAlign::Center)
        .color(color::QUESTION_TITLE)
        .margin([0.0, 0.0, size::QUESTION_TITLE_GAP, -extension])
        .passes(true)
        // The two wider web shadows fill the glyph atlas at Retina scale and leave
        // no room for the question, buttons and reporter text.
        .drop_shadow(shadow::QUESTION_TITLE.to_vec())
}

pub(super) fn bar_column(profile: Profile) -> Element {
    let mut dock = captioned_dock();
    if let Some(slot) = profile.slot(SlotName::PromptBar) {
        let bounds = slot.rect;
        let window = profile.window();
        let root_right = window.size.width - window.safe_area.right - DOCK_RIGHT;
        let root_bottom = window.size.height - window.safe_area.bottom - DOCK_BOTTOM;
        let left = bounds.x + bounds.width - root_right;
        // On desktop windows shorter than `DOCK_SHORT_WINDOW_HEIGHT`, the fixed bottom inset
        // lifts a multi-row prompt bar over the lower-right battlefield and the opening hand.
        // Drop the dock toward `DOCK_SHORT_BOTTOM` (leaving room for the turn-action caption
        // under the primary button) on short windows without moving taller ones.
        let short_drop = if window.size.height < size::DOCK_SHORT_WINDOW_HEIGHT {
            let span = size::DOCK_SHORT_WINDOW_HEIGHT - size::DOCK_MIN_WINDOW_HEIGHT;
            let fraction =
                ((size::DOCK_SHORT_WINDOW_HEIGHT - window.size.height) / span).clamp(0.0, 1.0);
            fraction * (DOCK_BOTTOM - size::DOCK_SHORT_BOTTOM)
        } else {
            0.0
        };
        let top = bounds.y + bounds.height - root_bottom + short_drop;
        // Keep the column in the root's flex layout so its title wraps with the buttons.
        // The desktop's phase stops stay beside the life total even when a smaller window
        // brings them close to the action dock. Wrap the dock before it reaches those stops.
        let width = if let Some(stops_right) = stops_right(profile) {
            bounds
                .width
                .min((bounds.x + bounds.width - stops_right - space::M).max(size::BUTTON_WIDTH))
        } else {
            bounds.width
        };
        dock = dock
            .max_width(width)
            .inset([Some(top), None, None, Some(left)]);
    }
    dock
}

pub(super) fn stops_right(profile: Profile) -> Option<f32> {
    profile
        .data()
        .hud
        .table
        .contains(&Piece::StepStops)
        .then(|| face_centre(Side::You, profile).x + size::STEPS_WIDTH / 2.0)
}

/// The line under the title of `prompt` that says how to answer, where the session sends one,
/// in body type `size` points high: Arena draws "Click an option below to select it." under
/// "Choose One" (`SN9QFe2kM4Y 14:02.5`).
pub(super) fn subtitle(prompt: &PromptView, words: &Words, size: f32) -> Option<Element> {
    (!prompt.subtitle.is_empty()).then(|| {
        text(&words.format(&prompt.subtitle))
            .style(TypeStyle {
                size,
                ..type_style::BODY
            })
            .text_align(TextAlign::Center)
            .passes(true)
    })
}
