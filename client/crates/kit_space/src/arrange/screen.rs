//! Fits screen-facing items while keeping each item reachable in the viewport.

use glam::Vec2;
use kit_base::geometry::{Rect, zoom_rect};
use kit_base::pose::Pose;

use super::Grid;
use super::press::{PressArea, Quad, Rectangle};
use crate::camera::Camera;

/// One screen-facing rectangle, with a clockwise turn in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenItem {
    pub rect: Rect,
    pub turn: f32,
}

impl ScreenItem {
    fn quad(self) -> Quad {
        let (sin, cos) = self.turn.to_radians().sin_cos();
        let half = Vec2::new(self.rect.width, self.rect.height) / 2.0;
        Quad::new(
            Rectangle {
                centre: Vec2::new(self.rect.x, self.rect.y) + half,
                half,
                axis: Vec2::new(cos, sin),
            }
            .corners(),
        )
    }
}

/// Item positions before scrolling, and the fixed window through which they are seen.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenLayout {
    pub items: Vec<ScreenItem>,
    pub viewport: Rect,
    pub scroll: f32,
    pub rows: bool,
    horizontal: bool,
}

impl ScreenLayout {
    #[must_use]
    pub fn grid(grid: Grid, count: usize, viewport: Rect, centred: bool) -> Self {
        Self {
            items: grid
                .boxes(count, viewport, centred)
                .map(|rect| ScreenItem { rect, turn: 0.0 })
                .collect(),
            viewport,
            scroll: (grid.size(count).y - viewport.height).max(0.0),
            rows: count > grid.columns,
            horizontal: false,
        }
    }

    /// Displays this layout in logical points, initially at the start of its scroll range.
    #[must_use]
    pub fn view(self, units_per_point: f32) -> ScreenView {
        ScreenView {
            region: zoom_rect(self.viewport, (Vec2::ZERO, 1.0 / units_per_point)),
            limit: self.scroll / units_per_point,
            offset: 0.0,
            units_per_point,
            layout: self,
        }
    }

    fn fits(&self, press: f32) -> bool {
        let screen = ScreenItem {
            rect: self.viewport,
            turn: 0.0,
        }
        .quad();
        let quads: Vec<_> = self.items.iter().map(|item| item.quad()).collect();
        // A card's exposed square must be inside the viewport and clear of every
        // card drawn over it, including neighbours whose rotation crosses its edge.
        quads.iter().enumerate().all(|(index, item)| {
            let press = PressArea::new(item, &screen, press);
            press
                .witness(
                    quads[index + 1..]
                        .iter()
                        .filter(|blocker| blocker.bounds.overlaps(item.bounds)),
                )
                .is_some()
        })
    }
}

/// A fitted layout and its clamped scroll offset. The viewport stays fixed as its contents
/// move. Scroll offsets and screen positions are in logical points.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenView {
    layout: ScreenLayout,
    region: Rect,
    limit: f32,
    offset: f32,
    units_per_point: f32,
}

impl ScreenView {
    #[must_use]
    pub fn scroll_direction(&self) -> Vec2 {
        if self.layout.horizontal {
            Vec2::X
        } else {
            Vec2::Y
        }
    }

    #[must_use]
    pub fn region(&self) -> Rect {
        self.region
    }

    #[must_use]
    pub fn offset(&self) -> f32 {
        self.offset
    }

    #[must_use]
    pub fn limit(&self) -> f32 {
        self.limit
    }

    /// The fixed clip of a layout whose contents can scroll.
    #[must_use]
    pub fn clip(&self) -> Option<Rect> {
        (self.limit > 0.0).then_some(self.region)
    }

    pub fn scroll_to(&mut self, offset: f32) {
        self.offset = offset.clamp(0.0, self.limit);
    }

    /// Projects an unscrolled pose at its current depth through the viewport.
    #[must_use]
    pub fn pose(&self, camera: &Camera, mut pose: Pose) -> Pose {
        if self.offset != 0.0 {
            camera.move_in_screen(&mut pose, -self.scroll_direction() * self.offset);
        }
        pose
    }

    /// Maps a logical screen point to the unscrolled layout's coordinates.
    #[must_use]
    pub fn content_point(&self, point: Vec2) -> Vec2 {
        (point + self.scroll_direction() * self.offset) * self.units_per_point
    }

    /// The insertion index in a row-major layout. Selects the nearest row by its centre and
    /// counts the items to the left of the pointer in that row.
    #[must_use]
    pub fn insertion_at(&self, point: Vec2) -> usize {
        let point = self.content_point(point);
        let items = &self.layout.items;
        let row = if self.layout.rows {
            let distance = |rect: Rect| (rect.y + rect.height / 2.0 - point.y).abs();
            items
                .iter()
                .map(|item| item.rect)
                .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
                .map(|rect| rect.y)
        } else {
            None
        };
        items
            .iter()
            .filter(|item| {
                row.is_some_and(|row| item.rect.y < row)
                    || (row.is_none_or(|row| item.rect.y <= row)
                        && item.rect.x + item.rect.width / 2.0 < point.x)
            })
            .count()
    }
}

/// Sizing and spacing for equal screen-facing rectangles.
#[derive(Clone, Copy)]
pub struct ScreenFit {
    pub aspect: f32,
    pub most: f32,
    pub least: f32,
    pub gap: f32,
    pub press: f32,
}

impl ScreenFit {
    pub fn widths(self) -> impl Iterator<Item = f32> {
        let least = self.least.min(self.most);
        let mut width = self.most;
        std::iter::from_fn(move || {
            let tried = width;
            width = if tried > least {
                (tried - 8.0).max(least)
            } else {
                -1.0
            };
            (tried >= 0.0).then_some(tried)
        })
    }

    #[must_use]
    pub fn size(self, width: f32) -> Vec2 {
        Vec2::new(width, width * self.aspect)
    }

    #[must_use]
    pub fn fitting_width(self, region: Rect) -> f32 {
        region.width.min(region.height / self.aspect).max(0.0)
    }

    #[must_use]
    pub fn rows(self, count: usize, region: Rect) -> ScreenLayout {
        ScreenLayout::grid(self.row_grid(count, region), count, region, true)
    }

    fn row_grid(self, count: usize, region: Rect) -> Grid {
        Grid::fit(
            count,
            Vec2::new(region.width, region.height),
            self.aspect,
            self.gap,
            self.press,
            self.widths(),
        )
    }

    fn scrolling_rows(self, count: usize, region: Rect) -> ScreenLayout {
        let mut grid = self.row_grid(count, region);
        // Rows stand a card and a gap apart. Where the region shows a whole first row and a
        // press square of the second only by overlapping them, the second row overlaps the
        // first (which keeps `step.y` of it uncovered), so that it can be pressed before
        // scrolling. In a region too short for that, the second row stays out of view below.
        let natural = grid.item.y + self.gap;
        let room = region.height - self.press;
        grid.step.y = if room >= self.press {
            natural.min(room)
        } else {
            natural
        };
        ScreenLayout::grid(grid, count, region, true)
    }

    /// Fits a fan when every rotated item has a press square. When that fan would hide a
    /// card, the cards stay in one row that scrolls sideways, as Arena's browser of a zone
    /// scrolls its one fan with a slider under it (`XQi0k3X_Zu0 4:39.0`), so that the row
    /// keeps clear of a heading under it.
    #[must_use]
    pub fn fan(self, count: usize, region: Rect, shape: FanShape) -> ScreenLayout {
        let gaps = gaps(count);
        let inner = inset(region, self.gap);
        let width = (inner.height / (self.aspect + shape.drop))
            .min(inner.width / (1.0 + shape.step * gaps))
            .min(inner.width - self.press * gaps)
            .max(self.least)
            .min(self.fitting_width(inner));
        let pitch = (shape.step * width)
            .min(Grid::pitch(inner.width, width, count, 0.0))
            .max(self.press);
        if count <= 1 || width + pitch * gaps <= inner.width {
            let fan = shape.row(count, self.size(width), pitch, region);
            if fan.fits(self.press) {
                return fan;
            }
        }
        self.scrolling_fan(count, region, shape)
    }

    /// Keeps the cards in one row. The viewport clips the ends when the fan's natural
    /// pitch would otherwise leave too little of a card exposed to press.
    #[must_use]
    pub fn scrolling_fan(self, count: usize, region: Rect, shape: FanShape) -> ScreenLayout {
        let inner = inset(region, self.gap);
        let width = self.most.min(self.fitting_width(inner));
        let height_with_turn = self.aspect + shape.drop + shape.turn.to_radians().sin().abs();
        let fan_width = width.min(inner.height / height_with_turn);
        let edge = self.gap + self.aspect * fan_width * shape.turn.to_radians().sin().abs() / 2.0;
        let pitch = (shape.step * fan_width).max(self.press + edge);
        let content = |width: f32, pitch: f32, inset: f32| Rect {
            width: (width + pitch * gaps(count) + 2.0 * inset).max(region.width),
            ..region
        };
        let band = content(fan_width, pitch, edge);
        let fan = shape.row(count, self.size(fan_width), pitch, band);
        let mut layout = if fan.fits(self.press) {
            fan
        } else {
            let grid = Grid::new(count, self.size(width), Vec2::new(self.gap, 0.0));
            ScreenLayout::grid(
                grid,
                count,
                content(width, width + self.gap, self.gap),
                true,
            )
        };
        layout.scroll = layout.viewport.width - region.width;
        layout.viewport = region;
        layout.horizontal = true;
        layout
    }
}

/// A curved row, with its preferred step and end drop as fractions of item width.
#[derive(Clone, Copy)]
pub struct FanShape {
    pub step: f32,
    pub drop: f32,
    pub turn: f32,
}

impl From<kit_base::data::profiles::Fan> for FanShape {
    fn from(fan: kit_base::data::profiles::Fan) -> Self {
        Self {
            step: fan.step,
            drop: fan.drop,
            turn: fan.turn,
        }
    }
}

impl FanShape {
    fn row(self, count: usize, size: Vec2, pitch: f32, region: Rect) -> ScreenLayout {
        let drop = self.drop * size.x;
        let grid = Grid::new(count, size, Vec2::new(pitch - size.x, 0.0));
        let mut band = region;
        band.y -= drop / 2.0;
        let mut fan = ScreenLayout::grid(grid, count, band, true);
        fan.viewport = region;
        for (index, item) in fan.items.iter_mut().enumerate() {
            let along = if count > 1 {
                2.0 * index as f32 / gaps(count) - 1.0
            } else {
                0.0
            };
            item.rect.y += drop * along * along;
            item.turn = self.turn * along;
        }
        fan
    }
}

fn gaps(count: usize) -> f32 {
    count.saturating_sub(1) as f32
}

#[must_use]
pub fn inset(region: Rect, gap: f32) -> Rect {
    let x = gap.min(region.width / 2.0).max(0.0);
    let y = gap.min(region.height / 2.0).max(0.0);
    Rect {
        x: region.x + x,
        y: region.y + y,
        width: (region.width - 2.0 * x).max(0.0),
        height: (region.height - 2.0 * y).max(0.0),
    }
}

mod groups;
mod pair;
pub use groups::{ScreenGroup, ScreenGroupLayout};
pub use pair::{CascadeFan, Paired};
