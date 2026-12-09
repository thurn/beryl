//! The tabs of a browser that shows one zone at a time: a chooser that targets cards in either
//! graveyard, or a choice of cards from a library and a graveyard.

use glam::Vec2;
use kit_base::data::profiles::{SizeClass, SlotName};
use kit_base::tokens::{size, space};
use kit_ui::element::{Anchor, Element, LayerDepth, column, row};
use kit_ui::widgets::{button, primary};
use vellum_protocol::prompt::{ButtonId, PromptView};

use super::Message;
use crate::hud::HudIn;

pub(super) fn tabs(prompt: &PromptView, input: &HudIn<'_>) -> Option<Element> {
    let active = prompt.from?;
    let mut buttons = prompt
        .buttons
        .iter()
        .filter_map(|button_view| {
            let ButtonId::ShowZone { player, zone } = button_view.id else {
                return None;
            };
            Some((button_view, player == active.player && zone == active.zone))
        })
        .peekable();
    buttons.peek()?;

    let slot = input.profile.slot(SlotName::PromptGraveyards)?.rect;
    let compact = input.profile.data().size_class == SizeClass::Compact;
    let floating = input.profile.data().hud.floating_prompt;
    let gap = space::S;
    // Phones use the 40-point touch target, as "View Battlefield" does, so landscape tabs clear the fan.
    let target = input.profile.data().checks.target_points;
    let height = target.max(if compact { 0.0 } else { size::BUTTON_HEIGHT });
    let width = if compact {
        (slot.width - gap) / 2.0
    } else {
        slot.width
    };
    let group = if compact { row() } else { column() };
    let mut tabs = group
        .name("zone tabs")
        .gap(gap)
        .children(buttons.map(|(tab, selected)| {
            let widget = if selected { primary } else { button };
            let mut tab_button = widget(&input.words.format(&tab.label))
                .min_height(height)
                .width(width)
                .min_width(0.0)
                .enabled(tab.enabled)
                .on_press(Message::Button(tab.id));
            tab_button.style.height = None;
            tab_button.style.padding = [0.0, gap, 0.0, gap];
            if let Some(metrics) = floating {
                // Keep both words readable when the stack leaves room for a narrow tab.
                tab_button.style.text.size = metrics.button_text;
                tab_button.style.fit = false;
                // Two lines of this text fit in the tab; a longer translation ends in an
                // ellipsis instead of wrapping past the tab's top and bottom edges.
                tab_button = tab_button.line_clamp(2);
            }
            tab_button
        }));
    let (y, aligned) = if compact {
        (slot.y, 0.0)
    } else {
        (slot.y + slot.height / 2.0, 0.5)
    };
    tabs.anchor = Some(Anchor::Point(Vec2::new(slot.x, y), Vec2::new(0.0, aligned)));
    tabs.layer_depth = LayerDepth::AboveCards;
    Some(tabs)
}
