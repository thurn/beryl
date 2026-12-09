//! The stack's placement: its spells and its abilities, bottom first, at the right of
//! the screen and placed relative to the camera (docs/vellum-3d.md, "Objects and
//! placement"). The top item is in front, and each item beneath it peeks out above and
//! to its left.

use vellum_protocol::protocol::{ObjectId, ObjectView, Side, StackItem, ZoneName};

use glam::{Quat, Vec2};

use super::place::{Placement, Rest, turn};
use super::{Camera, Layout, Place, RowWindow, StackData, Table};
use kit_base::pose::Pose;
use kit_scene::hit::{CELL, corner_bounds};
use kit_space::arrange::{AnchoredCascade, Cascade, CascadeLayout, Overflow};
use kit_ui::input::Rect;

/// Arena first displays the stack count at four items (`3SEgIYXJgdQ 44:53.5`).
pub const FIRST_STACK_COUNT: u64 = 4;

/// The fitted stack's cascade region and the depth of its cards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StackPlacement {
    Anchored(StackData),
    Centred(CentredStack),
}

/// A single, scrolling row about the column's middle, measured in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CentredStack {
    pub middle: f32,
    pub height: f32,
    /// In portrait, first try this width at the right edge with the actual
    /// battlefield cards clear. The conservative height is used on crowded boards.
    pub preferred_width: Option<f32>,
    pub step: f32,
    pub left: f32,
    pub right: f32,
    pub count_room: f32,
    pub depth: f32,
    pub step_depth: f32,
    /// The room left free at each end of `left..right`, and the same on a table whose players
    /// share their piles (`banded::Stack::ends` and `shared_ends`).
    pub ends: f32,
    pub shared_ends: f32,
    /// Whether the rows keep clear of the column, as they do of the desktop's stack
    /// (`clearance::left_of_stack`), rather than lying under its items.
    pub reserved: bool,
}

/// An item of the stack as placement reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnStack {
    /// The spell whose card is in this slot, and how many batched copies it represents.
    Spell { slot: ObjectId, copies: u64 },
    /// The ability with this number, on its controller's side, and how many batched triggers it
    /// represents.
    Ability { id: u32, side: Side, copies: u64 },
    /// An ability nothing numbered, which is not placed but takes its place on the stack, so
    /// that the items above it stand where they would if it were numbered.
    Unnumbered,
}

/// The items of `stack`, in order, each given with its number if it has one. An ability with
/// none takes the next of `numbers`, and one with neither is unnumbered. A spell resolving is
/// the top item: the game takes it off the stack as it begins to resolve, but its card's slot
/// stays among `stack_slots` until the card leaves the stack zone.
pub fn on_stack<'a>(
    stack: impl Iterator<Item = (&'a StackItem, Option<u32>)>,
    numbers: &[u32],
    stack_slots: impl Iterator<Item = ObjectId>,
) -> Vec<OnStack> {
    let mut numbers = numbers.iter().copied();
    let mut items: Vec<OnStack> = stack
        .map(|(item, id)| match item {
            StackItem::Spell { slot, count, .. } => OnStack::Spell {
                slot: *slot,
                copies: *count,
            },
            StackItem::Ability {
                controller, count, ..
            } => match id.or_else(|| numbers.next()) {
                Some(id) => OnStack::Ability {
                    id,
                    side: *controller,
                    copies: *count,
                },
                None => OnStack::Unnumbered,
            },
        })
        .collect();
    for slot in stack_slots {
        if !items
            .iter()
            .any(|item| matches!(*item, OnStack::Spell { slot: s, .. } if s == slot))
        {
            items.push(OnStack::Spell { slot, copies: 1 });
        }
    }
    items
}

/// The slots of the spells on `stack`, in order.
pub(super) fn spells(stack: &[OnStack]) -> Vec<ObjectId> {
    stack
        .iter()
        .filter_map(|item| match item {
            OnStack::Spell { slot, .. } => Some(*slot),
            OnStack::Ability { .. } | OnStack::Unnumbered => None,
        })
        .collect()
}

/// Places the stack's items, `stack` bottom first, at the right of the screen: the top
/// item in front, and each item beneath it peeking out above and to its left. A spell is
/// its card, one of `spells`, placed by object slot. An ability is drawn as a card too,
/// showing its source's face, and rests by its script's number in `placement.abilities`.
pub(super) fn place_stack(
    placement: &mut Placement,
    spells: &[&ObjectView],
    stack: &[OnStack],
    (layout, camera): (&Layout, &Camera),
    (arranged, units): (CascadeLayout, ProjectedUnits),
) {
    let count = stack.len();
    if let Some(decisions) = placement.decisions.as_mut() {
        decisions.stack = Some(super::place::ContainerDecision {
            items: count,
            overflow: arranged.overflow,
            press_points: layout.target,
        });
    }
    let (depth, step_depth) = match layout.stack {
        StackPlacement::Anchored(data) => (data.depth, data.step_depth),
        StackPlacement::Centred(data) => (data.depth, data.step_depth),
    };
    let before = count - arranged.window.first - arranged.window.shown;
    placement.rows.stack = RowWindow::new(
        before,
        arranged.window.shown,
        count - arranged.window.shown,
        (before, arranged.window.first),
    );
    let window = camera.window.size;
    let step_depth = step_depth.min(depth / (2.0 * count.max(1) as f32));
    let screen_pose = |index| {
        let (centre, visible) = arranged.item(count - 1 - index);
        let (ndc, height) = match units {
            ProjectedUnits::Points => (
                Vec2::new(
                    centre.x / window.width * 2.0 - 1.0,
                    1.0 - centre.y / window.height * 2.0,
                ),
                arranged.size.y / window.height,
            ),
            ProjectedUnits::HalfWindowHeight => (
                Vec2::new(centre.x * window.height / window.width, centre.y),
                arranged.size.y / 2.0,
            ),
        };
        (
            camera.screen_pose(
                ndc,
                depth - index as f32 * step_depth,
                Quat::IDENTITY,
                height,
            ),
            visible,
        )
    };
    placement.abilities.clear();
    // `spells` lists the spells of `stack` in its order, leaving out any whose card the table
    // does not hold.
    let mut spells = spells.iter().peekable();
    for (index, item) in stack.iter().enumerate() {
        let (turn, side, copies) = match *item {
            OnStack::Spell { slot, copies } => {
                let Some(object) = spells.next_if(|object| object.slot == slot) else {
                    continue;
                };
                (turn(object), object.controller, copies)
            }
            OnStack::Ability { side, copies, .. } => (0.0, side, copies),
            OnStack::Unnumbered => continue,
        };
        let (pose, visible) = screen_pose(index);
        let rest = Rest {
            pose: Pose { turn, ..pose },
            place: Place::Card {
                zone: ZoneName::Stack,
                side,
                row: None,
            },
            visible,
            copies,
            overlapped: false,
        };
        match *item {
            OnStack::Spell { slot, .. } => placement.set(slot, rest),
            OnStack::Ability { id, .. } => placement.abilities.push((id, rest)),
            OnStack::Unnumbered => {}
        }
    }
    placement.abilities.sort_unstable_by_key(|(id, _)| *id);
}

pub(super) enum ProjectedUnits {
    /// Logical points with the origin at the top left.
    Points,
    /// Half the window's height with the origin at the centre and y pointing up.
    HalfWindowHeight,
}

pub(super) fn arrange(
    layout: &Layout,
    camera: &Camera,
    items: (usize, usize),
    obstacles: impl Iterator<Item = Rest>,
) -> (CascadeLayout, ProjectedUnits) {
    match &layout.stack {
        StackPlacement::Centred(data) => {
            let ends = if layout.shape.is_shared() {
                data.shared_ends
            } else {
                data.ends
            };
            let ratio = camera.data.card.width / camera.data.card.height;
            let left = data.left + ends;
            let right = data.right - ends;
            let cascade = Cascade {
                direction: Vec2::NEG_X,
                step: data.step,
            };
            let preferred = data.preferred_width.filter(|_| items.0 != 0);
            let width = preferred.and_then(|width| {
                portrait_width(
                    (left, right, data.middle),
                    (width, ratio, layout.target),
                    (items.0, data.step, data.count_room),
                    obstacles
                        .filter(|rest| rest.visible)
                        .map(|rest| card_bounds(camera, rest.pose)),
                )
            });
            let size = width.map_or_else(
                || Vec2::new(data.height * ratio, data.height),
                |width| Vec2::new(width, width / ratio),
            );
            let mut placed = cascade.horizontal(
                (left, right, data.middle),
                size,
                (layout.target, data.count_room, width.is_some()),
                items,
            );
            if placed.overflow == Overflow::FullSize
                && preferred.is_some_and(|width| size.x < width)
            {
                placed.overflow = Overflow::Scaled;
            }
            (placed, ProjectedUnits::Points)
        }
        StackPlacement::Anchored(data) => {
            let (cascade, region, target) = anchored(data, camera, layout.target);
            (
                cascade.anchored(region, target, items),
                ProjectedUnits::HalfWindowHeight,
            )
        }
    }
}

/// The widest stack that fits from the right while leaving every visible permanent clear.
fn portrait_width(
    (left, right, middle): (f32, f32, f32),
    (preferred, ratio, target): (f32, f32, f32),
    (count, step, gutter): (usize, f32, f32),
    obstacles: impl Iterator<Item = Rect>,
) -> Option<f32> {
    let step = step.max(target);
    let least = target + 2.0 * CELL;
    let gaps = count.saturating_sub(1) as f32 * step;
    let scrolling = right - left - gaps < least;
    let (left, right) = if scrolling {
        (left + gutter, right - gutter)
    } else {
        (left, right)
    };
    let gaps = if scrolling {
        ((right - left - least).max(0.0) / step).floor() * step
    } else {
        gaps
    };
    let card_left_limit = right - gaps;
    let width = obstacles.fold(preferred.min(card_left_limit - left), |width, obstacle| {
        if obstacle.x - CELL >= right {
            return width;
        }
        // Smaller cards can clear an obstacle either horizontally or vertically.
        // A hit-test cell fits between their edges.
        let across = card_left_limit - (obstacle.x + obstacle.width) - CELL;
        let above_or_below = (obstacle.y - middle).max(middle - obstacle.y - obstacle.height);
        let vertical = 2.0 * ratio * (above_or_below - CELL);
        width.min(across.max(vertical))
    });
    (width >= least).then_some(width)
}

pub(super) fn card_bounds(camera: &Camera, pose: Pose) -> Rect {
    corner_bounds(camera.card_corners(pose.transform()))
}

impl Table {
    /// The box of the stack's visible window, in logical points from the screen's top left.
    #[must_use]
    pub fn stack_bounds(&self, count: usize) -> Option<(Vec2, Vec2)> {
        let window = self.rows().stack;
        let at_rest = count == window.shown() + window.last();
        if at_rest && self.layout().stack_follows_battlefield() {
            return self.objects().visible_stack_bounds(self.camera());
        }
        let (arranged, units) = arrange(
            self.layout(),
            self.camera(),
            (count, if at_rest { window.after() } else { 0 }),
            std::iter::empty(),
        );
        let (low, high) = arranged.bounds()?;
        Some(match units {
            ProjectedUnits::Points => (low, high),
            ProjectedUnits::HalfWindowHeight => to_screen_bounds(self.camera(), (low, high)),
        })
    }
}

/// Fit the camera-facing region in units of half the window height. A long stack
/// scrolls within its reserved column so its wrapped cards leave the battlefield reachable.
fn anchored(data: &StackData, camera: &Camera, target: f32) -> (Cascade, AnchoredCascade, f32) {
    let window = camera.window;
    let units = 2.0 / window.size.height;
    let aspect = window.size.width / window.size.height;
    let size = Vec2::new(camera.data.card.width / camera.data.card.height, 1.0) * data.height * 2.0;
    let target = target * units;
    let cascade = Cascade {
        direction: Vec2::new(-data.lean, 1.0),
        step: data.step,
    };
    let mut region = AnchoredCascade {
        foot: Vec2::new(aspect - data.right - size.x / 2.0, data.foot),
        ceiling: data.top,
        left: -aspect + window.safe_area.left * units,
        size,
        reach: data.reach,
        pitch: target * data.spare,
        least_scale: data.least_scale,
    };
    region.left = region.left.max(cascade.reservation(region).0.x);
    (cascade, region, target)
}

impl Layout {
    /// Whether placement of the stack reads the battlefield's visible cards.
    #[must_use]
    pub fn stack_follows_battlefield(&self) -> bool {
        matches!(self.stack, StackPlacement::Centred(data) if data.preferred_width.is_some())
    }

    /// The stack's clearance rectangle, even when it is empty, from top left to bottom right
    /// in logical points. Layouts that place the stack over other content reserve no space.
    #[must_use]
    pub fn stack_reservation(&self, camera: &Camera) -> Option<(Vec2, Vec2)> {
        let data = match &self.stack {
            StackPlacement::Anchored(data) => data,
            StackPlacement::Centred(column) => {
                let half = column.height / 2.0;
                return column.reserved.then(|| {
                    (
                        Vec2::new(column.left, column.middle - half),
                        Vec2::new(column.right, column.middle + half),
                    )
                });
            }
        };
        let (cascade, region, _) = anchored(data, camera, self.target);
        Some(to_screen_bounds(camera, cascade.reservation(region)))
    }
}

fn to_screen_bounds(camera: &Camera, (low, high): (Vec2, Vec2)) -> (Vec2, Vec2) {
    let window = camera.window.size;
    let half = window.height / 2.0;
    (
        Vec2::new(window.width / 2.0 + low.x * half, (1.0 - high.y) * half),
        Vec2::new(window.width / 2.0 + high.x * half, (1.0 - low.y) * half),
    )
}
