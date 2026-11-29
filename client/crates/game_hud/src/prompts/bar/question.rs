//! The desktop question dock, sized and placed in Beryl web's stage coordinates.

use super::view::captioned_dock;
use crate::hud::players::face_centre;
use beryl_protocol::protocol::Side;
use game_table::profiles::Profile;
use glam::Vec2;
use kit_base::data::profiles::{Piece, SlotName};
use kit_base::tokens::{color, shadow, size, space, type_style};
use kit_ui::element::{Anchor, Element, LayerDepth, TextAlign, text};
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

/// Fits the desktop dock to the same stage as the web table. Its bottom right stays put as
/// the contents change size or wrap.
pub(super) fn fit_question_dock(mut dock: Element, profile: Profile) -> Element {
    dock.layer_depth = LayerDepth::AboveCards;
    if let Some((stage, scale)) = profile.fitted_stage() {
        let corner = Vec2::new(
            stage.x + stage.width - DOCK_RIGHT * scale,
            stage.y + stage.height - DOCK_BOTTOM * scale,
        );
        dock.anchor = Some(Anchor::Point(corner, Vec2::ONE));
        dock.style.inset = [None; 4];
        dock.style.scale = scale;
        dock.style.scale_origin = Vec2::ONE;
    }
    dock
}

pub(super) fn bar_column(profile: Profile) -> Element {
    let mut dock = captioned_dock();
    if let Some(slot) = profile.slot(SlotName::PromptBar) {
        let bounds = slot.rect;
        let window = profile.window();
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

pub(super) fn stops_right(profile: Profile) -> Option<f32> {
    profile
        .data()
        .hud
        .table
        .contains(&Piece::StepStops)
        .then(|| face_centre(Side::You, profile).x + size::STEPS_WIDTH / 2.0)
}
