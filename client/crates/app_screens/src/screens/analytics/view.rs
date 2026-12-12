//! The Analytics prompt as the flat layer draws it: the window shaded behind a panel with the
//! title, the question and the two answers. Arena asks nothing like it, so it is built from the
//! settings sheet's panel and its two-button confirmation (UI Conventions, "Not seen in Arena").

use super::{Inputs, Message};
use glam::Vec2;
use kit_base::tokens::{color, size, space, type_style};
use kit_ui::element::{Align, Anchor, Element, Justify, LayerDepth, column, row, text};
use kit_ui::widgets::{button, primary};
use vellum_messages::Msg;

/// The shade over the whole window, which takes every press meant for what is under it, and
/// the panel in its middle.
pub(super) fn analytics(input: &Inputs) -> Element {
    let slot = match input.layout {
        super::Layout::Panel(slot) => slot,
        super::Layout::Card { compact } => {
            let card = kit_ui::widgets::amethyst::Card::fit(input.window, compact);
            let words = &input.words;
            return card
                .question(
                    &words.format(&Msg::screen_analytics_title()),
                    &words.format(&Msg::screen_analytics_body()),
                    card.action(&words.format(&Msg::screen_no()))
                        .on_press(Message::Answer(false)),
                    card.action(&words.format(&Msg::screen_yes()))
                        .on_press(Message::Answer(true)),
                )
                .name("analytics")
                .modal()
                .holds_focus();
        }
    };
    let window = input.window.size;
    let bounds = slot.rect;
    let panel = column()
        .name("analytics panel")
        .width(bounds.width.min(window.width))
        .padding(space::L)
        .gap(space::L)
        .background(color::PANEL)
        .radius(size::PANEL_RADIUS)
        .child(text(&input.words.format(&Msg::screen_analytics_title())).style(type_style::TITLE))
        .child(text(&input.words.format(&Msg::screen_analytics_body())))
        .child(
            row()
                .gap(space::M)
                .justify_content(Justify::End)
                // The two answers share the panel's width, whatever its size.
                .child(
                    button(&input.words.format(&Msg::screen_no()))
                        .min_width(0.0)
                        .grow(1.0)
                        .on_press(Message::Answer(false)),
                )
                .child(
                    primary(&input.words.format(&Msg::screen_yes()))
                        .min_width(0.0)
                        .grow(1.0)
                        .on_press(Message::Answer(true)),
                ),
        );
    let mut overlay = column()
        .name("analytics")
        .modal()
        .holds_focus()
        .background(color::BACKDROP)
        .width(window.width)
        .height(window.height)
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .child(panel);
    overlay.layer_depth = LayerDepth::Foreground;
    overlay.anchor = Some(Anchor::Point(Vec2::ZERO, Vec2::ZERO));
    overlay
}
