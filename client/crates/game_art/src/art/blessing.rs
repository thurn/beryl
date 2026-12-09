//! The city on the badge of the city's blessing.

use kit_base::tokens::color;
use kit_ui::element::{Element, Position, holder};

/// The city's width over its height.
const ASPECT: f32 = 1.25;

/// A walled city `height` points tall, drawn from the same rounded fills as the monarch's
/// crown: a wall, a tall middle tower with a dome and two lower towers beside it. Arena's
/// badge is a shield-shaped plate with a picture of a golden city (`uzg_P976qhc` 55:27.5);
/// Vellum draws its own marks.
#[must_use]
pub fn city(height: f32) -> Element {
    let width = height * ASPECT;
    let unit = height / 12.0;
    // Each fill as x, y, width and height in twelfths of the city's height.
    let fills = [
        [0.0, 9.0, 15.0, 3.0],
        [1.0, 5.0, 3.0, 5.0],
        [11.0, 5.0, 3.0, 5.0],
        [6.0, 2.5, 3.0, 7.5],
        [0.5, 3.5, 4.0, 2.0],
        [10.5, 3.5, 4.0, 2.0],
        [5.5, 0.0, 4.0, 3.0],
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
                .radius(unit * 1.0)
                .background(color::GOLD)
                .passes(true)
        }))
}
