//! The city on the badge of the city's blessing.

use kit_base::tokens::color;
use kit_ui::element::{Element, Position, holder};

/// The city's width over its height.
const ASPECT: f32 = 1.25;

/// A walled city `height` points tall, drawn from the same rounded fills as the monarch's
/// crown: a wall with two merlons, two crenellated towers and a taller middle tower with a dome
/// and a spire. Square-cornered merlons keep it from reading as a bar chart at badge size.
/// Arena's badge is a shield-shaped plate with a picture of a golden city (`uzg_P976qhc`
/// 55:27.5); Vellum draws its own marks.
#[must_use]
pub fn city(height: f32) -> Element {
    let width = height * ASPECT;
    let unit = height / 12.0;
    // Each fill as x, y, width, height and corner radius in twelfths of the city's height.
    let fills = [
        // The wall and its merlons between the towers.
        [0.0, 9.0, 15.0, 3.0, 0.5],
        [4.6, 7.8, 1.0, 1.6, 0.2],
        [9.4, 7.8, 1.0, 1.6, 0.2],
        // The side towers, each with two merlons.
        [1.0, 4.2, 3.0, 5.4, 0.3],
        [1.0, 2.8, 1.0, 1.8, 0.2],
        [3.0, 2.8, 1.0, 1.8, 0.2],
        [11.0, 4.2, 3.0, 5.4, 0.3],
        [11.0, 2.8, 1.0, 1.8, 0.2],
        [13.0, 2.8, 1.0, 1.8, 0.2],
        // The middle tower, its dome and its spire.
        [6.0, 3.6, 3.0, 6.0, 0.3],
        [5.6, 1.6, 3.8, 3.0, 1.9],
        [7.15, 0.0, 0.7, 2.0, 0.3],
    ];
    holder()
        .width(width)
        .height(height)
        .passes(true)
        .children(fills.map(|[x, y, w, h, r]| {
            holder()
                .position(Position::Absolute)
                .inset([Some(y * unit), None, None, Some(x * unit)])
                .width(w * unit)
                .height(h * unit)
                .radius(r * unit)
                .background(color::GOLD)
                .passes(true)
        }))
}
