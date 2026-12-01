//! The paw shown beside a revealed companion.

use kit_base::tokens::color;
use kit_ui::element::{Element, Position, holder};

/// A paw drawn from the same rounded fills as the HUD's other small marks.
#[must_use]
pub fn paw() -> Element {
    holder().width(16.0).height(16.0).passes(true).children(
        [
            [0.0, 5.0, 3.5, 4.5],
            [4.0, 2.0, 3.5, 4.5],
            [8.5, 2.0, 3.5, 4.5],
            [12.5, 5.0, 3.5, 4.5],
            [4.0, 8.0, 8.0, 6.0],
        ]
        .map(|[x, y, width, height]| {
            holder()
                .position(Position::Absolute)
                .inset([Some(y), None, None, Some(x)])
                .width(width)
                .height(height)
                .radius(3.0)
                .background(color::PRIMARY_RIM)
                .passes(true)
        }),
    )
}
