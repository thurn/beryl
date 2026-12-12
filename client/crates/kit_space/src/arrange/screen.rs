//! Fits screen-facing items while keeping each item reachable in the viewport.

use glam::{Quat, Vec2};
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
    /// The fan whose cards scrolled past an end stack at that end, if it is one, and the side
    /// of the square an item must show to be pressed.
    ends: Option<(FanShape, f32)>,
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
            ends: None,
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

    /// The fixed region of a layout whose contents can scroll.
    #[must_use]
    pub fn clip(&self) -> Option<Rect> {
        (self.limit > 0.0).then_some(self.region)
    }

    /// How far down the window the lowest item reaches, turn included, in logical points, or
    /// None for a layout with no items. Scrolling moves the items only along the scroll.
    #[must_use]
    pub fn lowest(&self) -> Option<f32> {
        (self.layout.items.iter())
            .map(|item| item.quad().bounds.max.y / self.units_per_point)
            .reduce(f32::max)
    }

    /// The rectangle the items are cut to when drawn: the scrolling region, except for a fan
    /// that stacks the items scrolled past its ends, which cuts none.
    #[must_use]
    pub fn cut(&self) -> Option<Rect> {
        self.clip().filter(|_| self.layout.ends.is_none())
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

    /// Projects the unscrolled pose of item `index` through the viewport. In a fan that stacks
    /// the items scrolled past its ends (`ScreenLayout::ends`), the item also slides along the
    /// fan's curve to where it now shows, turned and dropped as the fan is there, and an item
    /// stacked at the right end lies under the item left of it, as in Arena's search browser
    /// (`0VsYGs88NXA 26:50`). `depth_step` is how much nearer the eye each later item was put.
    #[must_use]
    pub fn pose_of(&self, camera: &Camera, index: usize, mut pose: Pose, depth_step: f32) -> Pose {
        let Some(Placed {
            item: placed, back, ..
        }) = self.placed(index)
        else {
            return self.pose(camera, pose);
        };
        let item = self.layout.items[index];
        let moved = Vec2::new(placed.rect.x - item.rect.x, placed.rect.y - item.rect.y);
        camera.move_in_screen(&mut pose, moved / self.units_per_point);
        // A pose turned clockwise by `turn` turns about the camera's z by `-turn`, and turns
        // about one axis add.
        pose.rotation *= Quat::from_rotation_z(-(placed.turn - item.turn).to_radians());
        if back > 0.0 {
            camera.move_in_depth(&mut pose, back * depth_step);
        }
        pose
    }

    /// Where item `index` shows in the viewport at the current scroll, in the layout's units.
    #[must_use]
    pub fn shown(&self, index: usize) -> Option<ScreenItem> {
        if let Some(placed) = self.placed(index) {
            return Some(placed.item);
        }
        let mut item = *self.layout.items.get(index)?;
        let shift = self.scroll_direction() * self.offset * self.units_per_point;
        item.rect.x -= shift.x;
        item.rect.y -= shift.y;
        Some(item)
    }

    /// Whether item `index` lies in the stack at an end of a fan under the stack's top item, so
    /// that only its edge shows and a press goes to it only once it is scrolled out of the stack.
    #[must_use]
    pub fn tucked(&self, index: usize) -> bool {
        self.placed(index).is_some_and(|placed| placed.tucked)
    }

    /// Whether item `index` lies in the stack at an end of a fan at the very place of the
    /// stack's top item and of the item between them, so that nothing of it shows even while
    /// the top item is raised. A caller may leave such an item undrawn: a long fan stacks most
    /// of its items this way, and drawing each one under the others costs the GPU every frame
    /// it scrolls.
    #[must_use]
    pub fn buried(&self, index: usize) -> bool {
        self.placed(index).is_some_and(|placed| placed.buried)
    }

    /// Where item `index` of a fan with stacked ends shows at the current scroll, in the
    /// layout's units. None for any other layout.
    #[expect(clippy::cast_precision_loss, reason = "a fan holds a few dozen items")]
    fn placed(&self, index: usize) -> Option<Placed> {
        let (shape, press) = self.layout.ends?;
        let items = &self.layout.items;
        let item = *items.get(index)?;
        let view = self.layout.viewport;
        let shift = self.offset * self.units_per_point;
        let count = items.len();
        let peek = shape.peek * item.rect.width;
        let stacked = usize::from(shape.stacked);
        // How far a card turned as at the fan's ends reaches past its unturned box on each side.
        let reach = item.rect.height * shape.turn.to_radians().sin().abs() / 2.0;
        // The left edge an item may have: no farther out than its place in the stack at either
        // end, where at most `stacked` items show an edge, and turned, still inside the view.
        let low = |at: usize| view.x + reach + peek * at.min(stacked) as f32;
        let high = |at: usize| {
            let room = view.x + view.width - reach - items[at].rect.width;
            (room - peek * (count - 1 - at).min(stacked) as f32).max(low(at))
        };
        let at_x = |at: usize| (items[at].rect.x - shift).clamp(low(at), high(at));
        let x = at_x(index);
        let half = ((view.width - item.rect.width) / 2.0 - reach).max(1.0);
        let along = ((x - view.x - reach - half) / half).clamp(-1.0, 1.0);
        let curve = |along: f32| shape.drop * item.rect.width * along * along;
        // The fan's top before its drop, from where the unscrolled item lies on the curve.
        let laid = 2.0 * index as f32 / gaps(count).max(1.0) - 1.0;
        let top = item.rect.y - curve(if count > 1 { laid } else { 0.0 });
        let placed = ScreenItem {
            rect: Rect {
                x,
                y: top + curve(along),
                ..item.rect
            },
            turn: shape.turn * along,
        };
        // The last item pressed against the left end tops the stack there, as every item lies
        // over the one before. The first item pressed against the right end tops the stack
        // there, over the item left of it, and each item after it lies under the one before
        // (`3SEgIYXJgdQ 30:05`).
        let left = (0..count)
            .rev()
            .find(|&at| items[at].rect.x - shift < low(at));
        let right = (0..count).find(|&at| items[at].rect.x - shift > high(at));
        let back = right.filter(|&right| index > right).map_or(0.0, |right| {
            let under = (index - right) as f32;
            2.0 * under + under / (count as f32 + 1.0)
        });
        // An item shows too little to press where the item over it lies nearer than a press
        // square: the left stack's top under the first item of the spread, or the last item of
        // the spread under the right stack's top, as either slides into its stack.
        let hidden = |under: usize| under + 1 < count && at_x(under + 1) - at_x(under) < press;
        let tucked = left.is_some_and(|left| index < left || (index == left && hidden(index)))
            || right.is_some_and(|right| index > right || (index + 1 == right && hidden(index)));
        // The items of a stack farther from the spread than `stacked` all lie where its top
        // does. The one next to the top stays drawn, to show under the top while it is raised.
        let same = |at: usize| (at_x(at) - x).abs() < f32::EPSILON;
        let buried = left.is_some_and(|left| index + 2 <= left && same(left))
            || right.is_some_and(|right| index >= right + 2 && same(right));
        Some(Placed {
            item: placed,
            back,
            tucked,
            buried,
        })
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

/// Where an item of a fan with stacked ends shows at the current scroll (`ScreenView::placed`).
struct Placed {
    item: ScreenItem,
    /// How many depth steps farther back than its own the item is drawn.
    back: f32,
    /// Whether it lies under the top of the stack at an end (`ScreenView::tucked`).
    tucked: bool,
    /// Whether nothing of it shows under the stack's top (`ScreenView::buried`).
    buried: bool,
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

    /// Keeps the cards in one row that scrolls sideways when the fan's natural pitch would
    /// otherwise leave too little of a card exposed to press. A fan stacks the cards scrolled
    /// past its ends at those ends, as Arena's search browser does (`0VsYGs88NXA 26:50`); a
    /// straight row, the fallback where even that fan hides a card, is cut off at its ends.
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
        let curved = fan.fits(self.press);
        let mut layout = if curved {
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
        // The fan's cards scrolled past an end stack there rather than being cut off.
        if curved && layout.scroll > 0.0 && shape.stacked > 0 {
            layout.ends = Some((shape, self.press));
        }
        layout
    }
}

/// A curved row, with its preferred step and end drop as fractions of item width. A row that
/// scrolls stacks the items scrolled past an end at that end, each `peek` of an item's width
/// beside the one over it, the `stacked` nearest the end showing an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FanShape {
    pub step: f32,
    pub drop: f32,
    pub turn: f32,
    pub peek: f32,
    pub stacked: u8,
}

impl From<kit_base::data::profiles::Fan> for FanShape {
    fn from(fan: kit_base::data::profiles::Fan) -> Self {
        Self {
            step: fan.step,
            drop: fan.drop,
            turn: fan.turn,
            peek: fan.peek,
            stacked: fan.stacked,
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
