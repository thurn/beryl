//! The sheared frame `Grid` measures a leaning element in: a table card drawn in perspective
//! stands upright in it.

use glam::Vec2;

use kit_frame::frame::Resolved;
use kit_ui::input::Rect;

use super::bounds;

/// A horizontal shear that maps a point on screen at `(x, y)` to `(x - lean * y, y)`: the frame
/// in which an element whose sides lean by `lean` points across for each point down stands
/// upright. `Grid` measures in it, and maps each point back to the screen to test a press.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Shear {
    pub(super) lean: f32,
}

/// The least lean, in points across for each point down, that `Shear::of` counts: below it a
/// card's sides are upright to within a hundredth of a point over its height.
const LEAST_LEAN: f32 = 1e-4;

impl Shear {
    pub(super) const NONE: Self = Self { lean: 0.0 };

    /// The shear that makes the sides of the quadrilateral `corners` upright: of its two pairs
    /// of opposite sides, the pair that runs nearer to straight down, averaged. A card drawn
    /// in perspective leans each side a little differently, so the frame stands both nearly
    /// upright. `NONE` when they are upright already or the quadrilateral has no height.
    pub(super) fn of(corners: [Vec2; 4]) -> Self {
        let across = (corners[1] - corners[0]) + (corners[2] - corners[3]);
        let down = (corners[3] - corners[0]) + (corners[2] - corners[1]);
        let side = if across.y.abs() * down.x.abs() > down.y.abs() * across.x.abs() {
            across
        } else {
            down
        };
        if side.y.abs() <= f32::EPSILON {
            return Self::NONE;
        }
        let lean = side.x / side.y;
        if lean.abs() < LEAST_LEAN {
            Self::NONE
        } else {
            Self { lean }
        }
    }

    /// The point on screen at `point` in the sheared frame.
    pub(super) fn to_screen(self, point: Vec2) -> Vec2 {
        Vec2::new(point.x + self.lean * point.y, point.y)
    }

    /// The box, in the sheared frame, of an element's corners.
    pub(super) fn bounds(self, element: &Resolved) -> Rect {
        let mut sheared = *element;
        for corner in &mut sheared.corners {
            *corner = Vec2::new(corner.x - self.lean * corner.y, corner.y);
        }
        bounds(&sheared)
    }

    /// The box on screen of `rect` in the sheared frame.
    pub(super) fn screen_bounds(self, rect: Rect) -> Rect {
        let mut element_box = [
            Vec2::new(rect.x, rect.y),
            Vec2::new(rect.x + rect.width, rect.y),
            Vec2::new(rect.x + rect.width, rect.y + rect.height),
            Vec2::new(rect.x, rect.y + rect.height),
        ];
        for corner in &mut element_box {
            *corner = self.to_screen(*corner);
        }
        let min = element_box
            .into_iter()
            .reduce(Vec2::min)
            .unwrap_or_default();
        let max = element_box
            .into_iter()
            .reduce(Vec2::max)
            .unwrap_or_default();
        Rect {
            x: min.x,
            y: min.y,
            width: max.x - min.x,
            height: max.y - min.y,
        }
    }
}
