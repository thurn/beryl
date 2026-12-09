//! The question the Quit key asks on a manual table (docs/ui-conventions.md, "Quitting from a
//! manual table"): whether to leave the table and quit Vellum, with Quit and Cancel. The web app
//! asks it in a native dialog, in the words of `table_quit` (`engine/crates/vellum_app/src/
//! table_keys.rs`); the client draws no native dialog, so it stands as a panel in the middle of
//! the window, which Escape or Cancel closes and Return or Quit answers.

use game_table::words::Words;
use glam::Vec2;
use vellum_messages::Msg;

use crate::features::table::Message as TableMessage;
use kit_base::tokens::{color, size, space, type_style};
use kit_ui::element::{Align, Anchor, Element, column, row, text};
use kit_ui::input::Size;
use kit_ui::widgets::{button, primary};

/// The question, in the middle of a window of `window`'s size.
#[must_use]
pub fn question(window: Size, words: &Words) -> Element {
    let buttons = row()
        .gap(space::M)
        .child(
            button(&words.format(&Msg::table_cancel()))
                .name("close")
                .on_press(TableMessage::Close),
        )
        .child(primary(&words.format(&Msg::table_remaining_quit())).on_press(TableMessage::Quit));
    let mut panel = column()
        .name("quit")
        .gap(space::L)
        .padding(space::L)
        .align_items(Align::Center)
        .background(color::PANEL)
        .border((color::METAL, size::BORDER))
        .radius(size::PANEL_RADIUS)
        .child(text(&words.format(&Msg::table_remaining_quit_title())).style(type_style::TITLE))
        .child(buttons);
    panel.anchor = Some(Anchor::Point(
        Vec2::new(window.width / 2.0, window.height / 2.0),
        Vec2::new(0.5, 0.5),
    ));
    panel
}
