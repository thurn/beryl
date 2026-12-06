//! The prompt bar while its card browser is put aside.

use beryl_messages::Msg;
use beryl_protocol::prompt::{PromptView, Purpose};
use glam::{Vec2, Vec3};
use kit_base::data::profiles::SlotName;
use kit_base::tokens::{color, shadow, space, type_style};
use kit_ui::element::{Anchor, Element, LayerDepth, TextAlign, holder, text};
use kit_ui::widgets::{button, primary};

use super::Message;
use crate::hud::HudIn;
use crate::prompts::has_browser;

pub(super) fn toggle(prompt: &PromptView, input: &HudIn<'_>) -> Option<Element> {
    let slot = input.profile.slot(SlotName::PromptBrowser)?.rect;
    has_browser(prompt).then(|| {
        let height = slot.height.max(input.profile.data().checks.target_points);
        // On the shortest desktop windows the scaled card tray reaches into the slot's fixed
        // upper-right inset. Lift the toggle above the tray so it clears the tray cards without
        // moving larger windows where the slot already sits to the tray's right.
        let mut y = slot.y;
        if input.profile.data().hud.floating_prompt.is_none() {
            let (tray, _) = input.profile.tray().on_window(input.window.size);
            if slot.x < tray.x + tray.width + space::S && y + height > tray.y {
                y = (tray.y - height - space::S).max(input.window.safe_area.top + space::S);
            }
        }
        // The chooser's upper-right button changes its label when pressed (3SEgIYXJgdQ 8:40.9,
        // 9-iWvWANENU 34:27.7, 6aai5sMxV1o 4:33.4).
        let mut toggle = if input.browser_hidden {
            primary(&input.words.format(&Msg::hud_remaining_view_browser()))
        } else {
            button(&input.words.format(&Msg::hud_game_over_view_battlefield()))
        }
        .width(slot.width)
        .min_width(0.0)
        .height(height)
        .on_press(Message::ToggleBrowser);
        toggle.style.padding = [0.0, space::S * 2.0, 0.0, space::S * 2.0];
        toggle.anchor = Some(Anchor::Point(Vec2::new(slot.x, y), Vec2::ZERO));
        toggle.layer_depth = LayerDepth::AboveCards;
        toggle
    })
}

pub(super) fn battlefield(prompt: &PromptView, input: &HudIn<'_>) -> Element {
    let instruction = (prompt.is(Purpose::ExileCost) || prompt.is(Purpose::ExileOtherCost))
        .then(|| instruction(prompt, input));
    holder()
        .name("prompt")
        .children(toggle(prompt, input))
        .children(instruction)
}

/// The exile cost keeps its instruction across the table while its chooser is put aside
/// (9-iWvWANENU 34:28.0). Other browsers hide their heading and subtitle while put aside.
fn instruction(prompt: &PromptView, input: &HudIn<'_>) -> Element {
    let (area, y) = input.profile.slot(SlotName::Phase).map_or_else(
        || {
            let y = input
                .profile
                .layout()
                .fit(input.window)
                .to_screen(Vec3::ZERO)
                .y;
            (crate::prompts::stage_rect(input), y)
        },
        |s| (s.rect, s.rect.y + s.rect.height / 2.0),
    );
    let acting_for = input.view.is_some_and(super::acting_for);
    let subtitle = input.words.format(&prompt.subtitle);
    let words = if subtitle.is_empty() {
        super::title(prompt, input.words, acting_for)
    } else if acting_for {
        input
            .words
            .format(&beryl_messages::Msg::hud_for_opponent_asks(
                prompt.subtitle.clone(),
            ))
    } else {
        subtitle
    };
    let mut label = text(&words)
        .style(type_style::BODY)
        .color(color::QUESTION_TITLE)
        .text_align(TextAlign::Center)
        .drop_shadow(shadow::QUESTION_TITLE.to_vec())
        .max_width(area.width)
        .passes(true);
    label.anchor = Some(Anchor::Point(
        Vec2::new(area.x + area.width / 2.0, y),
        Vec2::splat(0.5),
    ));
    label
}
