//! Desktop action docks and their captioned buttons.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_base::tokens::{color, size, space, type_style};

use crate::element::{Align, Anchor, Element, LayerDepth, Position, TextAlign, column, text};
use crate::layout::{DOCK_BOTTOM, DOCK_RIGHT};

/// A transparent column that stretches its action buttons to a common width.
#[must_use]
pub fn captioned_dock() -> Element {
    column()
        .name("prompt")
        .gap(space::M)
        .align_items(Align::Stretch)
        .min_width(size::BUTTON_WIDTH)
        .max_width(size::DOCK_MAX_WIDTH)
        .background([0; 4])
        .border(([0; 4], 0.0))
}

/// Let a button take the dock's width even when its own minimum width is larger.
#[must_use]
pub fn dock_sized(mut element: Element) -> Element {
    element.style.min_width = Some(0.0);
    element.align_self(Align::Stretch)
}

/// Keep the dock's bottom right fixed within the fitted stage as its contents wrap.
#[must_use]
pub fn fit_dock_to_stage(mut dock: Element, stage: Option<(Rect, f32)>) -> Element {
    dock.layer_depth = LayerDepth::AboveCards;
    if let Some((stage, scale)) = stage {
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

/// Place a side button and caption without shifting the main action in the dock.
#[must_use]
pub fn dock_action(pressed: Element, side_button: Option<Element>, caption: &str) -> Element {
    let height = size::BUTTON_HEIGHT;
    let side_button = side_button.map(|button| {
        button.position(Position::Absolute).inset([
            Some(0.0),
            None,
            None,
            Some(-(height + space::M)),
        ])
    });
    let caption = (!caption.is_empty()).then(|| {
        caption_text(caption).position(Position::Absolute).inset([
            Some(height + size::TURN_CAPTION_GAP),
            None,
            None,
            None,
        ])
    });
    column()
        .name("turn action")
        .align_items(Align::Center)
        .child(pressed)
        .children(side_button)
        .children(caption)
}

/// Add a caption in the normal layout below a button when there is one.
#[must_use]
pub fn captioned(pressed: Element, caption: &str) -> Element {
    if caption.is_empty() {
        return pressed;
    }
    column()
        .name("turn action")
        .gap(space::S)
        .align_items(Align::Center)
        .child(pressed)
        .child(caption_text(caption))
}

fn caption_text(caption: &str) -> Element {
    text(caption)
        .style(type_style::TURN_CAPTION)
        .color(color::TURN_CAPTION)
        .text_align(TextAlign::Center)
}
