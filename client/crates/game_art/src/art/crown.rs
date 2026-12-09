//! The crown on the monarch's badge.

use kit_base::tokens::color;
use kit_ui::element::{Element, Position, holder};

/// The crown's width over its height.
const ASPECT: f32 = 1.5;

/// A crown `height` points tall, drawn from the same rounded fills as the companion's paw: a
/// band, three points rising from it and a ball on each point. Arena's badge shows a picture
/// of a crown on a cushion (`gIhJjyoJ0_M` 38:23); Vellum draws its own marks.
#[must_use]
pub fn crown(height: f32) -> Element {
    let width = height * ASPECT;
    let unit = height / 12.0;
    // Each fill as x, y, width and height in twelfths of the crown's height.
    let fills = [
        [0.0, 8.0, 18.0, 4.0],
        [0.5, 3.5, 3.0, 6.0],
        [7.5, 2.5, 3.0, 7.0],
        [14.5, 3.5, 3.0, 6.0],
        [0.0, 1.0, 4.0, 3.0],
        [7.0, 0.0, 4.0, 3.0],
        [14.0, 1.0, 4.0, 3.0],
    ];
    holder()
        .width(width)
        .height(height)
        .passes(true)
        .children(fills.map(|[x, y, w, h]| {
            holder()
                .position(Position::Absolute)
                .inset([Some(y * unit), None, None, Some(x * unit)])
                .width(w * unit)
                .height(h * unit)
                .radius(unit * 1.5)
                .background(color::GOLD)
                .passes(true)
        }))
}
