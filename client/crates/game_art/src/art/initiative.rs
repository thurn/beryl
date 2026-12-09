//! The banner on the initiative's badge.

use kit_base::tokens::color;
use kit_ui::element::{Element, Position, holder};

/// The banner's width over its height.
const ASPECT: f32 = 1.0;

/// A banner `height` points tall, drawn from the same rounded fills as the monarch's crown: a
/// pole with a ball on top, and a flag flying from it with a tail cut in two. No recording
/// shows Arena's mark for the initiative, so Vellum draws its own.
#[must_use]
pub fn banner(height: f32) -> Element {
    let width = height * ASPECT;
    let unit = height / 12.0;
    // Each fill as x, y, width and height in twelfths of the banner's height.
    let fills = [
        [1.0, 1.5, 1.5, 10.5],
        [0.5, 0.0, 2.5, 2.5],
        [2.5, 2.0, 7.0, 5.0],
        [8.5, 2.0, 3.5, 2.0],
        [8.5, 5.0, 3.5, 2.0],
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
                .radius(unit * 0.8)
                .background(color::GOLD)
                .passes(true)
        }))
}
