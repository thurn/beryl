//! The desktop question dock, sized and placed in Vellum web's stage coordinates.

use super::captioned_dock;
use crate::hud::players::face_centre;
use game_table::profiles::Profile;
use game_table::words::Words;
use glam::Vec2;
use kit_base::data::profiles::{Piece, SlotName};
use kit_base::tokens::{color, shadow, size, space, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{Anchor, Element, TextAlign, column, text};
use kit_ui::layout::{DOCK_BOTTOM, DOCK_RIGHT};
use vellum_protocol::prompt::PromptView;
use vellum_protocol::protocol::Side;

/// The length in characters over which a question takes the compact type.
pub(super) const LONG_QUESTION: usize = 40;

/// The question wraps above the standard-width dock. Long questions extend to its left.
pub(super) fn question_title(asks: &str, title_length: usize) -> Element {
    // PromptBar.tsx uses the length of the session's title to choose the narrowly spaced type.
    let (style, extension) = if title_length > LONG_QUESTION {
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
        let scale = (window.size.height / size::SHORT_WINDOW_HEIGHT).min(1.0);
        if scale < 1.0 {
            let corner_x = bounds.x + bounds.width + DOCK_RIGHT * (1.0 - scale);
            let width = if let Some(stops_right) = stops_right(profile) {
                let available = (corner_x - stops_right - space::M) / scale;
                bounds.width.min(available.max(size::BUTTON_WIDTH))
            } else {
                bounds.width
            };
            return dock.max_width(width);
        }
        let root_right = window.size.width - window.safe_area.right - DOCK_RIGHT;
        let root_bottom = window.size.height - window.safe_area.bottom - DOCK_BOTTOM;
        let left = bounds.x + bounds.width - root_right;
        let top = bounds.y + bounds.height - root_bottom;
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

/// On short windows (< `size::SHORT_WINDOW_HEIGHT`), wraps `dock` in an unscaled holder so
/// the dock itself scales down into the bottom-right corner without pulling or scaling any
/// anchored prompt controls (such as divide steppers or pile overlays) later added as siblings.
pub(super) fn scale_short_dock(mut dock: Element, profile: Profile) -> Element {
    let Some(slot) = profile.slot(SlotName::PromptBar) else {
        return dock;
    };
    let window = profile.window();
    let scale = (window.size.height / size::SHORT_WINDOW_HEIGHT).min(1.0);
    if scale >= 1.0 {
        return dock;
    }
    let bounds = slot.rect;
    let t = ((size::SHORT_WINDOW_HEIGHT - window.size.height)
        / (size::SHORT_WINDOW_HEIGHT - size::MIN_WINDOW_HEIGHT))
        .clamp(0.0, 1.0);
    let bottom_inset = DOCK_BOTTOM * scale - t * size::SHORT_DOCK_BOTTOM_TIGHTEN;
    let corner = Vec2::new(
        bounds.x + bounds.width + DOCK_RIGHT * (1.0 - scale),
        bounds.y + bounds.height + DOCK_BOTTOM - bottom_inset,
    );
    // Because the scaled dock is anchored, Taffy lays it out under `MaxContent` width; give
    // unconstrained text children the dock's `max_width` so long titles wrap during measurement
    // and reserve their full multi-line height.
    if let Some(max_width) = dock.style.max_width {
        for child in &mut dock.children {
            if child.text.is_some()
                && child.style.width.is_none()
                && child.style.max_width.is_none()
            {
                child.style.max_width = Some(max_width);
            }
        }
    }
    dock.anchor = Some(Anchor::Point(corner, Vec2::ONE));
    dock.style.inset = [None; 4];
    dock.style.scale = scale;
    dock.style.scale_origin = Vec2::ONE;
    column().name("prompt").width(0.0).height(0.0).child(dock)
}

pub(super) fn stops_right(profile: Profile) -> Option<f32> {
    profile
        .data()
        .hud
        .table
        .contains(&Piece::StepStops)
        .then(|| face_centre(Side::YOU, profile).x + size::STEPS_WIDTH / 2.0)
}

/// The line under the title of `prompt` that says how to answer, where the session sends one,
/// in body type `size` points high: Arena draws "Click an option below to select it." under
/// "Choose One" (`SN9QFe2kM4Y 14:02.5`).
pub(in crate::prompts) fn subtitle(
    prompt: &PromptView,
    words: &Words,
    size: f32,
) -> Option<Element> {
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
