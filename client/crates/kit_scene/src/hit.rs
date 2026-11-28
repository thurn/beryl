//! Hit testing: which element a press at a point reaches, and where an element can be pressed
//! (docs/beryl-3d.md, "The test driver" and the "Reachable" rule of "Interface checks").
//!
//! The frame picks the frontmost node at each point, taking its clip and the depth of
//! overlapping cards into account.

use glam::Vec2;

use kit_frame::frame::{Frame, Place, Resolved, Role, StateBits, picking::Area};
use kit_ui::input::{Rect, Size};
use kit_ui::layout::{Layer, PointerTarget};

/// The index of the element a press at `point` (in logical points) reaches, if any.
#[must_use]
pub fn hit(frame: &Frame, point: Vec2) -> Option<u32> {
    hit_where(frame, point, |_| true)
}

/// The route reached by one pointer pick.
pub enum PointerHit {
    Layer(PointerTarget),
    Table(u32),
    Blocked,
    Empty,
}

/// Picks from the live screen layer and the last drawn table. Screen controls use current
/// layout so an input that scrolls or rebuilds the screen takes effect before the next draw.
#[must_use]
pub fn pointer(
    frame: &Frame,
    layer: &Layer,
    point: Vec2,
    open: bool,
    wheel: Option<(Vec2, f32)>,
    table_accepts: impl Fn(&Resolved) -> bool,
    region: impl Fn(&Resolved) -> bool,
) -> PointerHit {
    if let Some(target) = layer.pointer_target(point, open, wheel) {
        PointerHit::Layer(target)
    } else if layer.pointer_modal(open) {
        PointerHit::Blocked
    } else if let Some(index) = frame
        .pick(point, |node| {
            region(node)
                || ((node.place != Place::Layer || node.pose.is_some())
                    && catches_anywhere(node)
                    && table_accepts(node))
        })
        .or_else(|| {
            near_card(frame, point, |node| {
                (node.place != Place::Layer || node.pose.is_some()) && table_accepts(node)
            })
        })
    {
        PointerHit::Table(index)
    } else {
        PointerHit::Empty
    }
}

/// The frontmost hit accepted by a route's policy. A drag can look through the
/// item being carried to reach its destination.
pub(crate) fn hit_where(
    frame: &Frame,
    point: Vec2,
    accepts: impl Fn(&Resolved) -> bool,
) -> Option<u32> {
    let index = frame
        .pick(point, |element| {
            catches_anywhere(element) && accepts(element)
        })
        .or_else(|| near_card(frame, point, &accepts))?;
    Some(redirect(frame, point, index))
}

/// How far outside a card, in logical points, a press still reaches it where nothing else
/// catches the press. Between two cards nearer than twice this, a press reaches the nearer
/// (`near_card`), so their margins split the gap. A card on a touch layout may be drawn shorter
/// than a finger's target, and its press area is then the card and this margin around it.
pub const PRESS_MARGIN: f32 = 3.0;

/// Whether a press at each of a grid of points across `rect`, just inside its edges, reaches
/// element `index` or one of its descendants.
fn reached_everywhere(frame: &Frame, index: u32, rect: Rect) -> bool {
    const STEPS: u8 = 8;
    let inset = 0.25;
    (0..=STEPS).all(|row| {
        (0..=STEPS).all(|column| {
            let point = Vec2::new(
                rect.x + inset + (rect.width - 2.0 * inset) * f32::from(column) / f32::from(STEPS),
                rect.y + inset + (rect.height - 2.0 * inset) * f32::from(row) / f32::from(STEPS),
            );
            frame
                .pick(point, catches_anywhere)
                .is_some_and(|at| is_within(frame, redirect(frame, point, at), index))
        })
    })
}

/// How much smaller, in logical points, a copy under a pile's top card may be drawn: it lies a
/// little further up the table, where perspective draws it smaller.
const COPY_SIZE: f32 = 1.0;

/// How far, in logical points, an edge may stand from another and still count as the same.
const EDGE: f32 = 0.05;

/// The card a press at `point` reaches through its margin when it reaches nothing itself: of
/// the cards that catch a press and that `accepts`, the one whose box grown by `PRESS_MARGIN`
/// holds `point` and lies nearest it, the topmost of equally near ones.
fn near_card(frame: &Frame, point: Vec2, accepts: impl Fn(&Resolved) -> bool) -> Option<u32> {
    let mut best: Option<(f32, u32)> = None;
    for (index, element) in frame.resolved.iter().enumerate() {
        if element.role != Role::Card || !catches_anywhere(element) || !accepts(element) {
            continue;
        }
        let rect = bounds(element);
        let dx = (rect.x - point.x)
            .max(point.x - rect.x - rect.width)
            .max(0.0);
        let dy = (rect.y - point.y)
            .max(point.y - rect.y - rect.height)
            .max(0.0);
        let distance = dx.max(dy);
        if distance > PRESS_MARGIN {
            continue;
        }
        let index = index as u32;
        let nearer = best.is_none_or(|(least, other)| {
            distance < least || (distance == least && frame.compare_paint(index, other).is_gt())
        });
        if nearer {
            best = Some((distance, index));
        }
    }
    best.map(|(_, index)| index)
}

/// The size of card `index`'s press area with its margin: its box, when nothing that catches a
/// press overlaps it, grown on each side by `PRESS_MARGIN` or less where something else catches
/// a press nearer than that. A press between two cards reaches the nearer, so beside another
/// card the margin is half the gap between them; beside anything else, the gap; and on a side
/// where something drawn under the card reaches past it, none, unless it is a copy of the card
/// under it in a pile. `None` when it is no card, or
/// something other than its own descendants and ancestors may be drawn over its box.
/// `overlaps` must have been built from `frame`.
#[must_use]
pub fn press_area(frame: &Frame, overlaps: &Overlaps, index: u32) -> Option<Size> {
    let element = &frame.resolved[index as usize];
    if element.role != Role::Card || !catches_anywhere(element) {
        return None;
    }
    let rect = bounds(element);
    let grown = Rect {
        x: rect.x - PRESS_MARGIN,
        y: rect.y - PRESS_MARGIN,
        width: rect.width + 2.0 * PRESS_MARGIN,
        height: rect.height + 2.0 * PRESS_MARGIN,
    };
    // Left, right, top and bottom.
    let mut margins = [PRESS_MARGIN; 4];
    let mut covered_maybe = false;
    for other in overlaps.near(grown) {
        let near = &frame.resolved[other as usize];
        if other == index
            || is_within(frame, other, index)
            || is_within(frame, index, other)
            || !catches_anywhere(near)
        {
            continue;
        }
        let them = bounds(near);
        let across = them.y < rect.y + rect.height && them.y + them.height > rect.y;
        let along = them.x < rect.x + rect.width && them.x + them.width > rect.x;
        if intersection(rect, them).is_some() {
            // A copy under the top card of a pile shares the pile's input target with it, so a
            // press on the copy reaches the same permanent.
            let copy = near.role == Role::Card
                && !near.interactive
                && (them.width - rect.width).abs() < COPY_SIZE
                && (them.height - rect.height).abs() < COPY_SIZE;
            if copy {
                continue;
            }
            covered_maybe |= frame.may_paint_over(other, index);
            // Drawn under the card, it catches a press only where it reaches past the card's
            // edges, so the card keeps no margin on those sides.
            // A copy stacked straight up a pile shares the card's sides to within rounding.
            let past = [
                them.x < rect.x - EDGE,
                them.x + them.width > rect.x + rect.width + EDGE,
                them.y < rect.y - EDGE,
                them.y + them.height > rect.y + rect.height + EDGE,
            ];
            for (margin, past) in margins.iter_mut().zip(past) {
                if past {
                    *margin = 0.0;
                }
            }
            continue;
        }
        let share = if near.role == Role::Card { 0.5 } else { 1.0 };
        let gaps = [
            (across, rect.x - (them.x + them.width)),
            (across, them.x - (rect.x + rect.width)),
            (along, rect.y - (them.y + them.height)),
            (along, them.y - (rect.y + rect.height)),
        ];
        for (margin, (facing, gap)) in margins.iter_mut().zip(gaps) {
            if facing && gap >= 0.0 {
                *margin = margin.min(gap * share);
            }
        }
    }
    // Cards of one depth-tested band can cross, so paint order cannot say whether one drawn
    // near another covers it; presses across the card's box must reach it.
    if covered_maybe && !reached_everywhere(frame, index, rect) {
        return None;
    }
    let [left, right, top, bottom] = margins;
    Some(Size {
        width: rect.width + left + right,
        height: rect.height + top + bottom,
    })
}

fn redirect(frame: &Frame, point: Vec2, index: u32) -> u32 {
    let element = &frame.resolved[index as usize];
    // A shown card is the picture of its screen element. When that element has its
    // own input action, find it through the picture, within both of their clips.
    let host = element
        .state
        .has(StateBits::SHOWN)
        .then(|| frame.show_host(element.id))
        .flatten()
        .filter(|&host| {
            let host = &frame.resolved[host as usize];
            host.interactive && within(host, point)
        });
    host.unwrap_or(index)
}

/// The first element of the flat layer that is drawn over element `index` at `point` on a
/// panel of its own (`StateBits::PAINTED`), if any. Elements inside `index` are not counted.
/// One the pointer goes through leaves a press at `point` reaching `index`, so `hit` misses it,
/// but its fill can obscure `index`. A tint declared for controls that stay active is allowed.
#[must_use]
pub fn painted_over(frame: &Frame, index: u32, point: Vec2) -> Option<u32> {
    frame
        .paint_order()
        .skip_while(|&other| other != index)
        .skip(1)
        .find(|&other| {
            let element = &frame.resolved[other as usize];
            element.place == Place::Layer
                && element.state.has(StateBits::PAINTED)
                && !element.state.has(StateBits::DIMMING | StateBits::PASSES)
                && element.opacity > 0.0
                && within(element, point)
                && !is_within(frame, other, index)
        })
}

/// The largest rectangle, by area, inside element `index` where a press reaches that element
/// or one of its descendants. `None` when no part of it can be pressed.
#[must_use]
pub fn uncovered(frame: &Frame, index: u32) -> Option<Rect> {
    free_rect(frame, index, Size::default())
}

/// The largest rectangle, by area, at least `min` large, inside element `index` where a press
/// reaches that element or one of its descendants.
///
/// The element's bounding box is cut into cells along the edges of every box that overlaps it
/// and can decide what a press there reaches, and into cells at most `CELL` points large. A cell
/// is free when a press at its centre and just inside each of its corners reaches the element.
/// The answer is the largest run of free cells that forms a rectangle. A slanted edge that cuts
/// a cell without reaching any of those five points is missed, which can only make the answer
/// slightly too large.
#[must_use]
pub fn free_rect(frame: &Frame, index: u32, min: Size) -> Option<Rect> {
    let grid = Grid::new(frame, index, everything(frame), Shear::NONE);
    let free = grid.free_cells(frame, index, true);
    grid.search(&free, min, false)
}

/// Whether element `index` has a rectangle at least `min` large where a press reaches it or one
/// of its descendants, upright or leaning as the element's own sides lean. `overlaps` must have
/// been built from `frame`. It stops at the first such rectangle, which is what the "reachable"
/// check asks.
///
/// Upright, it is whether `free_rect` would find one. A table card leans toward the web's
/// vanishing point (`Pose::shear`), and a narrow one near a window's edge holds no upright
/// square of `min` though a press across most of its width reaches it. So when no upright
/// rectangle is found, the same search runs in the element's own leaning frame, where its sides
/// are upright: a rectangle there is a parallelogram on screen, `min.width` wide along every
/// line across it and `min.height` tall.
#[must_use]
pub fn has_free_rect(frame: &Frame, overlaps: &Overlaps, index: u32, min: Size) -> bool {
    let grid = Grid::new(
        frame,
        index,
        overlaps.near(grid_area(frame, index)),
        Shear::NONE,
    );
    if grid.clear_square(frame, index, min) {
        return true;
    }
    let free = grid.free_cells(frame, index, true);
    if grid.search(&free, min, true).is_some() {
        return true;
    }
    let shear = Shear::of(frame.resolved[index as usize].corners);
    if shear == Shear::NONE {
        return false;
    }
    let area = shear.screen_bounds(shear.bounds(&frame.resolved[index as usize]));
    let grid = Grid::new(frame, index, overlaps.near(area), shear);
    let free = grid.free_cells(frame, index, true);
    grid.search(&free, min, true).is_some()
}

/// A horizontal shear that maps a point on screen at `(x, y)` to `(x - lean * y, y)`: the frame
/// in which an element whose sides lean by `lean` points across for each point down stands
/// upright. `Grid` measures in it, and maps each point back to the screen to test a press.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shear {
    lean: f32,
}

/// The least lean, in points across for each point down, that `Shear::of` counts: below it a
/// card's sides are upright to within a hundredth of a point over its height.
const LEAST_LEAN: f32 = 1e-4;

impl Shear {
    const NONE: Self = Self { lean: 0.0 };

    /// The shear that makes the sides of the quadrilateral `corners` upright: of its two pairs
    /// of opposite sides, the pair that runs nearer to straight down, averaged. A card drawn
    /// in perspective leans each side a little differently, so the frame stands both nearly
    /// upright. `NONE` when they are upright already or the quadrilateral has no height.
    fn of(corners: [Vec2; 4]) -> Self {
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
    fn to_screen(self, point: Vec2) -> Vec2 {
        Vec2::new(point.x + self.lean * point.y, point.y)
    }

    /// The box, in the sheared frame, of an element's corners.
    fn bounds(self, element: &Resolved) -> Rect {
        let mut sheared = *element;
        for corner in &mut sheared.corners {
            *corner = Vec2::new(corner.x - self.lean * corner.y, corner.y);
        }
        bounds(&sheared)
    }

    /// The box on screen of `rect` in the sheared frame.
    fn screen_bounds(self, rect: Rect) -> Rect {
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

/// The elements of a frame filed by the squares of the screen their boxes touch, so that finding
/// the elements whose boxes overlap an area costs about as much as there are near it, not as
/// many as the frame has. Built once per frame by the checks that ask this of every element.
pub struct Overlaps {
    /// The top left corner of the square at column 0 and row 0, and each square's side.
    origin: Vec2,
    side: f32,
    columns: usize,
    rows: usize,
    /// The elements that touch each square, row by row, each in index order. Arrows never catch
    /// a press, so they are left out.
    squares: Vec<Vec<u32>>,
    boxes: Vec<Rect>,
}

/// The most squares `Overlaps` cuts the frame into along one axis.
const MOST_SQUARES: f32 = 64.0;

impl Overlaps {
    #[must_use]
    pub fn new(frame: &Frame) -> Self {
        let boxes: Vec<Rect> = frame.resolved.iter().map(bounds).collect();
        let (mut min, mut max) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for rect in &boxes {
            min = min.min(Vec2::new(rect.x, rect.y));
            max = max.max(Vec2::new(rect.x + rect.width, rect.y + rect.height));
        }
        if boxes.is_empty() {
            (min, max) = (Vec2::ZERO, Vec2::ONE);
        }
        let extent = (max - min).max(Vec2::ONE);
        let side = (extent.max_element() / MOST_SQUARES).max(1.0);
        let columns = (extent.x / side).ceil() as usize + 1;
        let rows = (extent.y / side).ceil() as usize + 1;
        let mut overlaps = Self {
            origin: min,
            side,
            columns,
            rows,
            squares: vec![Vec::new(); columns * rows],
            boxes,
        };
        for (index, element) in frame.resolved.iter().enumerate() {
            if never_catches(element.role) {
                continue;
            }
            let (left, top, right, bottom) = overlaps.span(overlaps.boxes[index]);
            for row in top..=bottom {
                for column in left..=right {
                    overlaps.squares[row * columns + column].push(index as u32);
                }
            }
        }
        overlaps
    }

    /// The columns and rows of the squares `rect` touches, clamped to the frame's: left, top,
    /// right and bottom, inclusive.
    fn span(&self, rect: Rect) -> (usize, usize, usize, usize) {
        let cell = |value: f32, origin: f32, most: usize| {
            (((value - origin) / self.side).floor().max(0.0) as usize).min(most - 1)
        };
        (
            cell(rect.x, self.origin.x, self.columns),
            cell(rect.y, self.origin.y, self.rows),
            cell(rect.x + rect.width, self.origin.x, self.columns),
            cell(rect.y + rect.height, self.origin.y, self.rows),
        )
    }

    /// The elements, other than those that never catch a press, whose boxes share some area with `area`, in index order.
    fn near(&self, area: Rect) -> Vec<u32> {
        let (left, top, right, bottom) = self.span(area);
        let mut near = Vec::new();
        for row in top..=bottom {
            for column in left..=right {
                near.extend(&self.squares[row * self.columns + column]);
            }
        }
        near.sort_unstable();
        near.dedup();
        near.retain(|&other| intersection(area, self.boxes[other as usize]).is_some());
        near
    }
}

/// The elements that can be drawn over element `index`, share part of its box and catch a press,
/// other than its own descendants, in index order: what can keep a press from reaching it.
/// `overlaps` must have been built from `frame`.
#[must_use]
pub fn covering(frame: &Frame, overlaps: &Overlaps, index: u32) -> Vec<u32> {
    let mut over = overlaps.near(bounds(&frame.resolved[index as usize]));
    over.retain(|&other| {
        !is_within(frame, other, index)
            && catches_anywhere(&frame.resolved[other as usize])
            && frame.may_paint_over(other, index)
    });
    over
}

/// How much of element `index`'s area is covered by other elements, from 0 to 1, measured on
/// the same cells as `free_rect`, each counted by its centre.
#[must_use]
pub fn covered(frame: &Frame, index: u32) -> f32 {
    let grid = Grid::new(frame, index, everything(frame), Shear::NONE);
    let element = &frame.resolved[index as usize];
    if grid.alone && catches_anywhere(element) {
        // Nothing but the element and its descendants overlaps it, and the element catches a
        // press anywhere inside it, so a press inside it always reaches it or a descendant.
        return 0.0;
    }
    let free = grid.free_cells(frame, index, false);
    let columns = grid.xs.len() - 1;
    let (mut inside, mut open) = (0.0, 0.0);
    for (row, pair) in grid.ys.windows(2).enumerate() {
        for (column, xs) in grid.xs.windows(2).enumerate() {
            let center = Vec2::new(f32::midpoint(xs[0], xs[1]), f32::midpoint(pair[0], pair[1]));
            if !within(element, center) {
                continue;
            }
            let area = (xs[1] - xs[0]) * (pair[1] - pair[0]);
            inside += area;
            if free[row * columns + column] {
                open += area;
            }
        }
    }
    if inside <= 0.0 {
        return 0.0;
    }
    1.0 - open / inside
}

/// The axis-aligned bounding box of an element's corners, in logical points.
#[must_use]
pub fn bounds(element: &Resolved) -> Rect {
    corner_bounds(element.corners)
}

/// The axis-aligned box of four projected corners, in logical points.
#[must_use]
pub fn corner_bounds(corners: [Vec2; 4]) -> Rect {
    let min = corners.into_iter().fold(corners[0], Vec2::min);
    let max = corners.into_iter().fold(corners[0], Vec2::max);
    Rect {
        x: min.x,
        y: min.y,
        width: max.x - min.x,
        height: max.y - min.y,
    }
}

/// Whether `ancestor` is `index` or one of its ancestors in the tree.
#[must_use]
pub fn is_within(frame: &Frame, index: u32, ancestor: u32) -> bool {
    let mut at = index;
    while at != u32::MAX {
        if at == ancestor {
            return true;
        }
        at = frame.resolved[at as usize].parent;
    }
    false
}

/// Whether `inner` lies wholly inside `outer`, allowing for rounding.
#[must_use]
pub fn contains(outer: Rect, inner: Rect) -> bool {
    const SLACK: f32 = 0.01;
    inner.x >= outer.x - SLACK
        && inner.y >= outer.y - SLACK
        && inner.x + inner.width <= outer.x + outer.width + SLACK
        && inner.y + inner.height <= outer.y + outer.height + SLACK
}

/// The area two rectangles share, as a rectangle, or `None` when they only touch or are apart.
#[must_use]
pub fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > x && bottom > y).then_some(Rect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

/// Whether a press inside `element` lands on it, ignoring what covers it. One the pointer goes
/// through (`StateBits::PASSES`) never does.
fn catches_anywhere(element: &Resolved) -> bool {
    !never_catches(element.role) && element.opacity > 0.0 && !element.state.has(StateBits::PASSES)
}

/// Whether an element of `role` never catches a press: a decoration.
fn never_catches(role: Role) -> bool {
    matches!(role, Role::Arrow | Role::Mark)
}

/// Whether `point` is inside the element's quadrilateral and its clip.
#[must_use]
pub fn within(element: &Resolved, point: Vec2) -> bool {
    Area::Quad(element.corners, element.clip).contains(point)
}

/// Every element of `frame` other than those that never catch a press, in index order.
fn everything(frame: &Frame) -> Vec<u32> {
    (0..frame.resolved.len() as u32)
        .filter(|&index| !never_catches(frame.resolved[index as usize].role))
        .collect()
}

/// The part of an element's box a press can land on: its box cut to its clip, or `None` when
/// the clip hides all of it.
#[must_use]
pub fn visible_bounds(element: &Resolved) -> Option<Rect> {
    let area = bounds(element);
    match element.clip {
        Some(clip) => intersection(area, clip),
        None => Some(area),
    }
}

/// The area `Grid` measures element `index` on: its box, cut to its clip.
fn grid_area(frame: &Frame, index: u32) -> Rect {
    let element = &frame.resolved[index as usize];
    visible_bounds(element).unwrap_or_else(|| {
        let area = bounds(element);
        Rect {
            x: area.x,
            y: area.y,
            width: 0.0,
            height: 0.0,
        }
    })
}

/// The cells `free_rect` and `covered` measure an element on: its box cut along the edges of
/// every box that overlaps it and can decide what a press reaches there, and then into cells no
/// larger than `CELL` points, so that the cells along a slanted edge of a card drawn in
/// perspective are small.
struct Grid {
    xs: Vec<f32>,
    ys: Vec<f32>,
    /// The elements whose boxes overlap the element's and that can decide what a press inside
    /// its box reaches, itself among them.
    candidates: Vec<u32>,
    /// Whether every candidate is the element or one of its descendants.
    alone: bool,
    /// The largest width and height of a cell.
    cell: Vec2,
    /// The frame the grid's cells and boxes are measured in.
    shear: Shear,
}

/// The largest side of a cell, in logical points, and the most cuts a grid makes along one
/// axis to keep to it. A slanted edge through a cell leaves the cell out of the free area, so
/// beside each such edge the grid can miss up to a cell of an element's uncovered area.
pub const CELL: f32 = 4.0;
const MOST_CUTS: f32 = 64.0;

impl Grid {
    /// The grid for element `index`, from `near`: the elements other than arrows whose boxes
    /// may overlap its own, in index order, a superset of those that do.
    ///
    /// Of those, only the element, its descendants and what is drawn over the lowest of them
    /// can decide whether a press reaches it. Where an element drawn under all of them is the
    /// topmost to catch a press, none of them catches it, so the press reaches some other
    /// element whether or not that one is counted. Leaving such elements out keeps a card in
    /// a crowded row from being measured against every card drawn under it.
    ///
    /// The grid is measured in the frame `shear` maps the screen to. With a shear, its area is
    /// the element's whole box in that frame: its clip, a rectangle on screen, is a
    /// parallelogram there, and a press tested outside it reaches nothing anyway.
    fn new(frame: &Frame, index: u32, near: Vec<u32>, shear: Shear) -> Self {
        let area = if shear == Shear::NONE {
            grid_area(frame, index)
        } else {
            shear.bounds(&frame.resolved[index as usize])
        };
        let box_of = |other: u32| shear.bounds(&frame.resolved[other as usize]);
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        let mut cell = Vec2::ZERO;
        for (edges, start, length, side) in [
            (&mut xs, area.x, area.width, &mut cell.x),
            (&mut ys, area.y, area.height, &mut cell.y),
        ] {
            let cuts = (length / CELL).ceil().clamp(1.0, MOST_CUTS) as u32;
            edges.extend((0..=cuts).map(|cut| start + length * cut as f32 / cuts as f32));
            *side = length / cuts as f32;
        }
        let mut overlapping = Vec::with_capacity(near.len());
        let mut lowest = index;
        for other in near {
            if other != index && intersection(area, box_of(other)).is_none() {
                continue;
            }
            let inside = is_within(frame, other, index);
            if inside && frame.compare_paint(lowest, other).is_gt() {
                lowest = other;
            }
            overlapping.push((other, inside));
        }
        let mut candidates = Vec::with_capacity(overlapping.len());
        let mut alone = true;
        for (other, inside) in overlapping {
            if !inside && !frame.may_paint_over(other, lowest) {
                continue;
            }
            alone &= inside;
            candidates.push(other);
            if other == index {
                continue;
            }
            let shared =
                intersection(area, box_of(other)).expect("only overlapping elements are kept");
            xs.extend([shared.x, shared.x + shared.width]);
            ys.extend([shared.y, shared.y + shared.height]);
        }
        if shear != Shear::NONE {
            // A card drawn in perspective leans its two sides a little differently, so in the
            // sheared frame they stand a fraction of a point off the box's edges. Cut there too,
            // or the cells along both sides would each hold a sliver outside the card and be
            // lost, a cell from each side of the free area.
            for corner in frame.resolved[index as usize].corners {
                xs.push(corner.x - shear.lean * corner.y);
                ys.push(corner.y);
            }
        }
        if candidates.binary_search(&index).is_err() {
            // An element with an empty area overlaps nothing, itself included.
            candidates.push(index);
            candidates.sort_unstable();
        }
        for edges in [&mut xs, &mut ys] {
            edges.sort_by(f32::total_cmp);
            edges.dedup_by(|a, b| (*a - *b).abs() < 0.001);
        }
        candidates.sort_unstable_by(|&a, &b| frame.compare_paint(b, a));
        Self {
            xs,
            ys,
            candidates,
            alone,
            cell,
            shear,
        }
    }

    /// Whether a square centred on element `index`, larger than `min` by two cells on each
    /// axis, lies inside the element and its clip and overlaps no other candidate's box except
    /// its descendants'. Then a press anywhere in it reaches the element or a descendant, and
    /// the cells wholly inside it, which `free_cells` finds free, span at least `min`: the
    /// grid would find a free rectangle that large, so it need not be built.
    fn clear_square(&self, frame: &Frame, index: u32, min: Size) -> bool {
        let element = &frame.resolved[index as usize];
        if !catches_anywhere(element) {
            return false;
        }
        let centre = element.corners.iter().copied().sum::<Vec2>() / 4.0;
        let half = (Vec2::new(min.width, min.height) + 2.0 * self.cell) / 2.0;
        let square = Rect {
            x: centre.x - half.x,
            y: centre.y - half.y,
            width: 2.0 * half.x,
            height: 2.0 * half.y,
        };
        let corners = [
            centre - half,
            Vec2::new(centre.x + half.x, centre.y - half.y),
            centre + half,
            Vec2::new(centre.x - half.x, centre.y + half.y),
        ];
        // The quadrilateral and the clip are convex, so they hold the square when they hold
        // its corners.
        corners.iter().all(|&corner| within(element, corner))
            && self.candidates.iter().all(|&other| {
                other == index
                    || is_within(frame, other, index)
                    || intersection(square, bounds(&frame.resolved[other as usize])).is_none()
            })
    }

    /// The largest rectangle of free cells at least `min` large, by area, or with `first` the
    /// first one found.
    fn search(&self, free: &[bool], min: Size, first: bool) -> Option<Rect> {
        let (columns, rows) = (self.xs.len() - 1, self.ys.len() - 1);
        let mut best: Option<(f32, Rect)> = None;
        for left in 0..columns {
            // `open[row]` is whether every cell from `left` to `right` in that row is free.
            let mut open = vec![true; rows];
            for right in left..columns {
                let width = self.xs[right + 1] - self.xs[left];
                let mut any = false;
                for (row, open) in open.iter_mut().enumerate() {
                    *open &= free[row * columns + right];
                    any |= *open;
                }
                if !any {
                    // Wider runs from `left` hold no free cell either.
                    break;
                }
                if width < min.width {
                    continue;
                }
                let mut top = 0;
                for (bottom, &open) in open.iter().enumerate() {
                    if !open {
                        top = bottom + 1;
                        continue;
                    }
                    let height = self.ys[bottom + 1] - self.ys[top];
                    if height < min.height {
                        continue;
                    }
                    let area = width * height;
                    if best.is_none_or(|(most, _)| area > most) {
                        best = Some((
                            area,
                            Rect {
                                x: self.xs[left],
                                y: self.ys[top],
                                width,
                                height,
                            },
                        ));
                        if first {
                            return best.map(|(_, rect)| rect);
                        }
                    }
                }
            }
        }
        best.map(|(_, rect)| rect)
    }

    /// Whether a press at `point`, in the grid's frame, reaches element `index` or one of its
    /// descendants.
    fn reaches(&self, frame: &Frame, index: u32, point: Vec2) -> bool {
        let point = self.shear.to_screen(point);
        frame
            .pick_from(point, self.candidates.iter().copied(), catches_anywhere)
            .is_some_and(|at| is_within(frame, redirect(frame, point, at), index))
    }

    /// Whether each cell is free, row by row. With `whole`, a press at the cell's centre and
    /// just inside each of its corners must reach the element; otherwise only at its centre.
    fn free_cells(&self, frame: &Frame, index: u32, whole: bool) -> Vec<bool> {
        let mut free = Vec::with_capacity((self.xs.len() - 1) * (self.ys.len() - 1));
        for ys in self.ys.windows(2) {
            for xs in self.xs.windows(2) {
                let center = Vec2::new(f32::midpoint(xs[0], xs[1]), f32::midpoint(ys[0], ys[1]));
                if !whole {
                    free.push(self.reaches(frame, index, center));
                    continue;
                }
                let inset = 0.01_f32
                    .min((xs[1] - xs[0]) / 4.0)
                    .min((ys[1] - ys[0]) / 4.0);
                let (left, right) = (xs[0] + inset, xs[1] - inset);
                let (top, bottom) = (ys[0] + inset, ys[1] - inset);
                let points = [
                    center,
                    Vec2::new(left, top),
                    Vec2::new(right, top),
                    Vec2::new(right, bottom),
                    Vec2::new(left, bottom),
                ];
                free.push(
                    points
                        .into_iter()
                        .all(|point| self.reaches(frame, index, point)),
                );
            }
        }
        free
    }
}
