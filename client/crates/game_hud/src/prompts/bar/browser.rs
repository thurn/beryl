//! The prompt bar while its card browser is put aside.

use beryl_protocol::prompt::{PromptView, Purpose};
use glam::Vec2;
use kit_base::data::profiles::SlotName;
use kit_base::tokens::{color, space, type_style};
use kit_ui::element::{Anchor, Element, LayerDepth, TextAlign, holder, text};
use kit_ui::widgets::{button, primary};

use super::Message;
use crate::hud::HudIn;
use crate::prompts::has_browser;

// The chooser's upper-right button changes its label when pressed (3SEgIYXJgdQ 8:40.9,
// 9-iWvWANENU 34:27.7, 6aai5sMxV1o 4:33.4).
const VIEW_BATTLEFIELD: &str = "View Battlefield";
const VIEW_BROWSER: &str = "View Browser";

pub(super) fn toggle(prompt: &PromptView, input: &HudIn<'_>) -> Option<Element> {
    let slot = input.profile.slot(SlotName::PromptBrowser)?.rect;
    if !has_browser(prompt) {
        return None;
    }
    let height = slot.height.max(input.profile.data().checks.target_points);
    let mut toggle = if input.browser_hidden {
        primary(VIEW_BROWSER)
    } else {
        button(VIEW_BATTLEFIELD)
    }
    .width(slot.width)
    .min_width(0.0)
    .height(height)
    .on_press(Message::ToggleBrowser);
    let padding = space::S + space::S;
    toggle.style.padding = [0.0, padding, 0.0, padding];
    toggle.anchor = Some(Anchor::Point(Vec2::new(slot.x, slot.y), Vec2::ZERO));
    toggle.layer_depth = LayerDepth::AboveCards;
    Some(toggle)
}

pub(super) fn battlefield(prompt: &PromptView, input: &HudIn<'_>) -> Element {
    holder()
        .name("prompt")
        .children(toggle(prompt, input))
        .children(instruction(prompt, input))
}

/// The exile cost keeps its instruction across the table while its chooser is put aside
/// (9-iWvWANENU 34:28.0). Hand and graveyard choices hide their heading and subtitle.
fn instruction(prompt: &PromptView, input: &HudIn<'_>) -> Option<Element> {
    if !prompt.is(Purpose::ExileCost) && !prompt.is(Purpose::ExileOtherCost) {
        return None;
    }
    let area = input.profile.slot(SlotName::Phase).map_or_else(
        || input.profile.fitted_stage().map(|(stage, _)| stage),
        |slot| Some(slot.rect),
    )?;
    let words = super::title(prompt, input.view.is_some_and(super::view::acting_for));
    let mut label = text(&words)
        .style(type_style::BODY)
        .color(color::SECONDARY_INK)
        .text_align(TextAlign::Center)
        .max_width(area.width)
        .passes(true);
    label.anchor = Some(Anchor::Point(
        Vec2::new(area.x + area.width / 2.0, area.y + area.height / 2.0),
        Vec2::splat(0.5),
    ));
    Some(label)
}
