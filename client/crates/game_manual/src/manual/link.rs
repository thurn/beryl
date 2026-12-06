//! The other seat's connection to a hosted or joined table (docs/manual-multiplayer.md), as the
//! web's `LinkBanner` and `useTableLink` (`ui/src/table/LinkBanner.tsx` and
//! `ui/src/table/link.ts`) show it. While the connection is down (`LinkState::Reconnecting`)
//! or the other player has left (`LinkState::Left`), every input to the table is frozen and the
//! step banner names the other player under the window's top. A table the other player left
//! also offers Lobby, which leaves it. The guest redials by itself, and the table's next view,
//! which carries the restored link, unfreezes the input.

use beryl_messages::Msg;
use beryl_protocol::PlayerView;
use beryl_protocol::protocol::LinkState;
use game_table::words::Words;
use glam::Vec2;

use crate::features::table::Message as TableMessage;
use game_hud::hud::notices::step_banner;
use kit_base::data::flat::LinkBanner;
use kit_base::tokens::{color, size, space, type_style};
use kit_ui::element::{Align, Anchor, Element, column, text};
use kit_ui::input::Size;
use kit_ui::widgets::button;

/// Whether `link` freezes the table's input.
#[must_use]
pub const fn blocks(link: LinkState) -> bool {
    matches!(link, LinkState::Reconnecting | LinkState::Left)
}

/// Whether the table in `view` is frozen because its connection is down or the other player
/// left.
#[must_use]
pub fn frozen(view: &PlayerView) -> bool {
    view.table.as_ref().is_some_and(|table| blocks(table.link))
}

/// The banner the table shows while its input is frozen, with the failure the table reported
/// (`error`, as the web's table toast shows it) and Lobby under it once the other player has
/// left, standing `top` points below the top of a window of `window`'s size; none while the
/// connection is up.
#[must_use]
pub fn banner(
    view: &PlayerView,
    window: Size,
    top: f32,
    error: Option<&str>,
    metrics: LinkBanner,
    words: &Words,
) -> Option<Element> {
    let table = view.table.as_ref()?;
    let opponent = words.format(&Msg::hud_notices_opponent());
    let peer = table.peer_name.as_deref().unwrap_or(&opponent);
    let title = match table.link {
        LinkState::Left => words.format(&Msg::table_remaining_left(peer)),
        LinkState::Reconnecting => words.format(&Msg::table_remaining_reconnecting(peer)),
        LinkState::Alone => words.format(table.ai.as_ref()?.error.as_ref()?),
        LinkState::Connected { .. } => return None,
    };
    let width = metrics.width.min(window.width - 2.0 * space::M);
    let notice = step_banner(&title, None)
        .name("link")
        .width(width)
        .background(color::PANEL)
        .border((color::METAL, size::BORDER));
    let lobby = (table.link == LinkState::Left).then(|| {
        button(&words.format(&Msg::table_command_table_lobby())).on_press(TableMessage::Leave)
    });
    let mut shown = column()
        .name("connection")
        .align_items(Align::Center)
        .gap(space::S)
        .child(notice)
        .children(error.map(|error| {
            text(error)
                .style(type_style::SCREEN_BODY)
                .color(color::EMBER)
        }))
        .children(lobby);
    shown.anchor = Some(Anchor::Point(
        Vec2::new(window.width / 2.0, top),
        Vec2::new(0.5, 0.0),
    ));
    Some(shown)
}

/// The desktop banner's offset, matching the web's `.table-link` padding. Compact
/// profiles give the banner a slot below the opponent's life text.
#[must_use]
pub fn top(window: Size, metrics: LinkBanner) -> f32 {
    metrics.top.min(metrics.top_share * window.height)
}
