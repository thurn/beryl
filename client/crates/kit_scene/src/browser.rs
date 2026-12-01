//! A modal browser shell and the scrolling grid of items it holds.

use glam::Vec2;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::Role;
use kit_space::arrange::Grid;
use kit_ui::element::{Align, Anchor, Element, Overflow, column, row, text};
use kit_ui::input::Size;

use crate::grid::grid_element;

/// A centered viewer with optional count, close control and footer actions.
#[must_use]
pub fn viewer_dialog(
    (window, centre): (Size, Vec2),
    (title, count): (&str, &str),
    cards: usize,
    minimum_width: f32,
    close: Option<Element>,
    body: Element,
    actions: Vec<Element>,
) -> Element {
    #[expect(clippy::cast_precision_loss, reason = "at most five columns")]
    let columns = (cards as f32).clamp(1.0, size::VIEWER_COLUMNS);
    let width = (columns * size::VIEWER_CARD + (columns - 1.0) * size::VIEWER_GAP + 2.0 * space::L)
        .max(minimum_width);
    let header = row()
        .name("header")
        .align_items(Align::Center)
        .gap(size::VIEWER_GAP)
        .child(text(title).style(type_style::TITLE).color(color::GOLD))
        .child(text(count).grow(1.0).color(color::TEXT_DIM))
        .children(close);
    let mut panel = column()
        .name("viewer")
        .width(width)
        .gap(space::M)
        .background(color::PANEL)
        .radius(space::M)
        .child(header)
        .child(body);
    if !actions.is_empty() {
        panel = panel.child(row().name("actions").gap(space::M).children(actions));
    }
    panel.style.padding = [space::M, space::L, space::L, space::L];
    panel.anchor = Some(Anchor::Point(centre, Vec2::splat(0.5)));
    let mut shell = column()
        .name("overlay")
        .width(window.width)
        .height(window.height)
        .background(color::BACKDROP)
        .holds_focus()
        .child(panel);
    shell.anchor = Some(Anchor::Point(Vec2::ZERO, Vec2::ZERO));
    shell
}

/// The scrolling grid of `boxes`, as many columns as the cards fill up to
/// `size::VIEWER_COLUMNS`, or "Nothing here." for none.
pub fn grid(boxes: Vec<Element>) -> Element {
    scroll_grid(boxes, viewer_columns())
}

#[must_use]
pub fn scroll_grid(boxes: Vec<Element>, columns: usize) -> Element {
    if boxes.is_empty() {
        return text("Nothing here.").color(color::TEXT_DIM);
    }
    show_grid(Element::new(Role::List), boxes, columns)
        .name("cards")
        .max_height(size::VIEWER_HEIGHT)
        .overflow(Overflow::Scroll)
        .scroll_fade(size::VIEWER_FADE)
}

/// The grid of `boxes`, as many columns as the cards fill up to `size::VIEWER_COLUMNS`.
pub fn cards(boxes: Vec<Element>) -> Element {
    show_grid(Element::new(Role::List), boxes, viewer_columns())
}

/// Places standard-size card boxes in the grid used by a viewer or a manual tray.
pub fn show_grid(element: Element, boxes: Vec<Element>, columns: usize) -> Element {
    let count = boxes.len();
    let size = boxes
        .first()
        .map_or(Vec2::new(size::VIEWER_CARD, 0.0), |card| {
            Vec2::new(
                card.style.width.unwrap_or(size::VIEWER_CARD),
                card.style.height.unwrap_or(0.0),
            )
        });
    let grid = Grid::new(columns, size, Vec2::splat(size::VIEWER_GAP));
    grid_element(element, boxes, grid, grid.size(count).x, false)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the token holds a column count"
)]
pub fn viewer_columns() -> usize {
    size::VIEWER_COLUMNS as usize
}
