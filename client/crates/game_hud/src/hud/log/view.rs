//! The desktop log column and the phone log sheet.

use glam::Vec2;

use super::{LIST, LogEntry, LogKind, Message, shown};
use game_table::words::Words;
use kit_base::geometry::Rect;
use kit_base::tokens::{color, size, space, type_style};
use kit_ui::element::{
    Align, Anchor, Element, Justify, LayerDepth, column, holder, row as flex_row, text,
};
use kit_ui::widgets::{icon_button, icons, list};
use vellum_messages::Msg;

pub(super) fn log_column(
    open: bool,
    entries: &[LogEntry],
    toggle: Rect,
    area: Rect,
    words: &Words,
) -> Element {
    let name = if open { "Hide log" } else { "Show log" };
    let mut button = icon_button(icons::LOG, name)
        .selected(open)
        .on_press(Message::Toggle);
    button.anchor = Some(Anchor::Point(Vec2::new(toggle.x, toggle.y), Vec2::ZERO));
    let shown = (open && !entries.is_empty()).then(|| {
        // On the desktop the oldest lines fade out under the list's top edge, as
        // `.game-log-list`'s mask fades them; the phone's sheet has no mask.
        let list = list_entries(entries, words)
            .width(area.width)
            .max_height(area.height);
        let mut panel = column()
            .name("log panel")
            .width(area.width)
            .max_height(area.height)
            .radius(size::LOG_RADIUS)
            .background(color::LOG)
            .mask(kit_base::tokens::gradient::LOG_MASK)
            .child(list);
        panel.layer_depth = LayerDepth::AboveCards;
        panel.anchor = Some(Anchor::Point(Vec2::new(area.x, area.y), Vec2::ZERO));
        panel
    });
    if shown.is_some() {
        button.layer_depth = LayerDepth::AboveCards;
    }
    let mut root = holder().name("log").child(button);
    if let Some(panel) = shown {
        // While the log panel is open, it sits above cards (including opening hands and trays)
        // and takes input so presses on the log cannot reach cards behind it.
        root = root.modal().child(panel);
        root.anchor = Some(Anchor::Point(Vec2::ZERO, Vec2::ZERO));
    }
    root
}

/// The log's list of `entries`, oldest first, with padding and no background of its own.
fn list_entries(entries: &[LogEntry], words: &Words) -> Element {
    let last = entries.len().saturating_sub(1);
    let rows = (entries.iter().enumerate()).map(|(at, entry)| {
        // A line said before, such as a second trigger of the same ability, is named with its
        // count, so that no two rows share a name.
        let before = (entries[..at].iter())
            .filter(|earlier| earlier.line.text == entry.line.text)
            .count();
        row(entry, before, (at == last, at == 0), words)
    });
    let mut log_list = list(LIST, rows);
    let (x, y) = (size::LOG_PADDING_X, size::LOG_PADDING_Y);
    log_list.style.padding = [y, x, y, x];
    log_list
}

/// The log's list of `entries`, oldest first, on its panel, with no size or place of its own:
/// the sheet places it in the log slot.
fn panel(entries: &[LogEntry], words: &Words) -> Element {
    list_entries(entries, words)
        .radius(size::LOG_RADIUS)
        .background(color::LOG)
}

/// One entry's row: a turn's heading in gold capitals, a countered spell in orange, anything
/// else in the dim text color, the newest in the text color. A row whose words `before` earlier
/// rows say too is named with its count, as "Blood Artist triggered (2)".
fn row(entry: &LogEntry, before: usize, (last, first): (bool, bool), words: &Words) -> Element {
    let line = &entry.line;
    let (style, tint) = match line.kind {
        LogKind::Turn => (type_style::LOG_TURN, color::LOG_TURN),
        LogKind::Counter => (type_style::LOG, color::LOG_COUNTER),
        LogKind::Action if last => (type_style::LOG, color::LOG_LAST),
        LogKind::Action => (type_style::LOG, color::LOG_TEXT),
    };
    let words = shown(line, words);
    let name = if before == 0 {
        line.text.clone()
    } else {
        format!("{} ({})", line.text, before + 1)
    };
    let row = text(&words).style(style).color(tint).name(&name);
    if line.kind == LogKind::Turn && !first {
        row.margin([size::LOG_TURN_GAP, 0.0, 0.0, 0.0])
    } else {
        row
    }
}

/// The log as a sheet over the table while it is open (`LogSheet` in
/// `ui/src/stage/PhoneChrome.tsx`): the column's width, between the opponent's strip and the hand,
/// with its heading and close button. The list appears once there are entries and scrolls to
/// the newest entry.
pub(super) fn sheet(entries: &[LogEntry], area: Rect, words: &Words) -> Element {
    let heading = flex_row()
        .align_items(Align::Center)
        .justify_content(Justify::SpaceBetween)
        .child(text(&words.format(&Msg::screen_log())).style(type_style::TITLE))
        .child(icon_button(icons::CLOSE, "Close log").on_press(Message::Toggle));
    let list = (!entries.is_empty()).then(|| {
        panel(entries, words)
            .grow(1.0)
            .shrink(1.0)
            .min_height(size::ICON_BUTTON)
    });
    let mut sheet = column()
        .name("log sheet")
        .width(area.width)
        .max_height(area.height)
        .padding(space::M)
        .gap(space::S)
        .background(color::PANEL)
        .border((color::METAL, size::BORDER))
        .radius(size::PANEL_RADIUS)
        .child(heading)
        .children(list);
    sheet.layer_depth = LayerDepth::AboveCards;
    sheet.anchor = Some(Anchor::Point(Vec2::new(area.x, area.y), Vec2::ZERO));
    sheet
}
