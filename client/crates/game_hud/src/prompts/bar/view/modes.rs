//! A compact layout for the rules text of a spell's modes.

use beryl_protocol::prompt::{PromptButton, PromptView};
use glam::Vec2;
use kit_base::tokens::{color, size, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{
    Align, Anchor, Direction, Element, Justify, LayerDepth, TextAlign, column, text,
};
use kit_ui::widgets::list;

use super::{PromptSlots, subtitle};
use crate::hud::placement_scene::PlacementScene;
use crate::prompts::bar_buttons;

/// Modal spell labels can take several lines. Keep the heading and choices together in the
/// play area, above the viewer's life orb, and let the choices scroll if they need more room.
pub(super) fn view(
    prompt: &PromptView,
    asks: &str,
    slots: &PromptSlots<'_>,
    landscape: bool,
) -> Element {
    let gap = slots.metrics.gap;
    let area = slots.clearance;
    let top = area.y + gap;
    let bottom = slots
        .scene
        .and_then(PlacementScene::viewer_controls_bounds)
        .map_or(area.y + area.height, |orb| orb.y.min(area.y + area.height))
        - gap;
    let (start, end) = if landscape {
        slots.middle_room()
    } else {
        (area.x, area.x + area.width)
    };
    let left = start.max(area.x + gap);
    let right = end.min(area.x + area.width - gap);
    let width = right - left;
    let width = if landscape {
        width
    } else {
        width.min(size::DOCK_MAX_WIDTH)
    };
    let button_width = if landscape {
        let columns = size::MODE_LANDSCAPE_COLUMNS;
        (width - (columns - 1.0) * gap) / columns
    } else {
        width
    };
    let buttons = bar_buttons(prompt).map(|button| mode_button(button, button_width, slots));
    let mut choices = list("modes", buttons)
        .gap(gap)
        .align_items(Align::Stretch)
        .justify_content(if landscape {
            Justify::Center
        } else {
            Justify::Start
        })
        .min_height(0.0)
        .shrink(1.0);
    choices.layer_depth = LayerDepth::AboveCards;
    if landscape {
        choices.style.direction = Direction::Row;
        choices.style.wrap = true;
    }
    let subtitle_size = if landscape {
        type_style::MENU.size
    } else {
        type_style::BODY.size
    };
    let mut heading = column()
        .align_items(Align::Stretch)
        .shrink(0.0)
        .padding(gap)
        .background(color::PANEL)
        .radius(slots.metrics.pill_text)
        .passes(true)
        .child(
            text(asks)
                .style(TypeStyle {
                    size: slots.metrics.pill_text,
                    ..type_style::TITLE
                })
                .text_align(TextAlign::Center)
                .passes(true),
        )
        .children(subtitle(prompt, subtitle_size));
    heading.layer_depth = LayerDepth::AboveCards;
    let mut prompt = column()
        .name("prompt")
        .width(width)
        .height((bottom - top).max(0.0))
        .gap(gap)
        .align_items(Align::Stretch)
        .justify_content(Justify::Center)
        .child(heading)
        .child(choices);
    prompt.anchor = Some(Anchor::Point(
        Vec2::new(f32::midpoint(left, right), top),
        Vec2::new(0.5, 0.0),
    ));
    prompt
}

/// A mode button grows for its wrapped label, measured inside its padding and border.
fn mode_button(button: &PromptButton, width: f32, slots: &PromptSlots<'_>) -> Element {
    let mut element = slots.button(button).width(width).shrink(0.0);
    let mut label = text(&button.label)
        .style(element.style.text)
        .text_align(TextAlign::Center)
        .passes(true);
    label.style.color = if button.enabled {
        element.style.color
    } else {
        Some(color::DISABLED_INK)
    };
    let padding = slots.metrics.gap / 2.0;
    element.text = None;
    element.style.fit = false;
    element.style.direction = Direction::Column;
    element.style.height = None;
    element.style.padding[0] = padding;
    element.style.padding[2] = padding;
    element
        .min_height(slots.dock.height)
        .align_items(Align::Stretch)
        .justify_content(Justify::Center)
        .child(label)
}
