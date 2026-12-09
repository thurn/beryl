//! Point queries over scene nodes, including layout between two finished frames.

use std::cmp::Reverse;

use glam::Vec2;
use kit_base::geometry::Rect;

use super::{Band, ElementId, Frame, FrameBuilder, PaintBand, Resolved, order::ordered};

mod table;
pub use table::{PickTable, PickingSnapshot};

/// A layout region reached by a drop on otherwise empty space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropRegion {
    pub id: ElementId,
    /// The outline to show when the pointer reaches this region.
    pub bounds: Rect,
    /// The hit area may extend beyond the outline, for example to the window's edge.
    pub area: Area,
}

impl FrameBuilder<'_> {
    /// Records that only the modal at `root` and its descendants accept input.
    /// Resolved screen elements are written in tree order, after the table.
    ///
    /// # Panics
    ///
    /// If `root` is not an index of a resolved element.
    pub fn restrict_input(&mut self, root: u32) {
        let (before, modal) = self.frame.resolved.split_at_mut(root as usize);
        let after = modal[1..]
            .iter()
            .position(|node| node.parent < root || node.parent == u32::MAX)
            .map_or(modal.len(), |position| position + 1);
        for node in before.iter_mut().chain(&mut modal[after..]) {
            node.interactive = false;
        }
    }

    /// Registers an empty-space drop region. The first registered region wins at a shared edge.
    pub fn drop_region(&mut self, region: DropRegion) {
        self.frame.drop_regions.push(region);
    }
}

impl Frame {
    /// Every declared empty-space drop region of this frame.
    #[must_use]
    pub fn drop_regions(&self) -> &[DropRegion] {
        &self.drop_regions
    }

    /// The declared drop region at `point`, after the caller has checked for an object hit.
    #[must_use]
    pub fn drop_region_at(&self, point: Vec2) -> Option<DropRegion> {
        self.drop_regions
            .iter()
            .find(|region| region.area.contains(point))
            .copied()
    }

    /// The frontmost eligible element at `point` in logical points, before any input
    /// redirection such as a shown card's screen host.
    pub fn pick(&self, point: Vec2, accepts: impl Fn(&Resolved) -> bool) -> Option<u32> {
        self.pick_from(point, self.paint_order().rev(), accepts)
    }

    /// Picks from a subset of nodes in front-to-back paint order, as used by coverage checks.
    pub fn pick_from(
        &self,
        point: Vec2,
        front_first: impl Iterator<Item = u32> + Clone,
        accepts: impl Fn(&Resolved) -> bool,
    ) -> Option<u32> {
        let node = |index: u32| &self.resolved[index as usize];
        let accepts = &accepts;
        let covers = |index| {
            let element = node(index);
            accepts(element) && Area::Quad(element.corners, element.clip).contains(point)
        };
        let mut hits = front_first.filter(|&index| covers(index));
        let first = hits.next()?;
        // Flat layers and input regions, such as a pile's hit box, keep scene order.
        let Some(first_band) = self.depth_card_band(first) else {
            return Some(first);
        };
        let band = PaintBand::of(node(first));
        let others = hits
            .take_while(|&index| PaintBand::of(node(index)) == band)
            .filter_map(|index| Some((index, self.depth_card_band(index)?)));
        let mut others = others.peekable();
        if others.peek().is_none() {
            return Some(first);
        }
        let cards = std::iter::once((first, first_band)).chain(others);
        let opaque = |band| matches!(band, Band::Opaque | Band::MovingOpaque);
        // Opaque cards write depth with Less. The closest one wins, with ties going to
        // the card submitted first (nearer origin, then later registration).
        let written = cards
            .clone()
            .filter(|&(_, band)| opaque(band))
            .map(|(index, _)| self.opaque_depth_key(index, point, band))
            .min();
        // Blended cards draw later with LessEqual and leave depth unchanged. The last card
        // passing the opaque depth test paints over the others, even at the same depth.
        let blended = cards
            .filter(|&(_, band)| !opaque(band))
            .filter_map(|(index, pass)| {
                let (depth, center) = self.card_depths(node(index), point, band);
                written
                    .is_none_or(|(limit, ..)| ordered(depth) <= limit)
                    .then_some((pass, Reverse(ordered(center)), index))
            })
            .max();
        Some(blended.map_or_else(
            || written.map_or(first, |(.., Reverse(index))| index),
            |(.., index)| index,
        ))
    }

    /// Whether two opaque hits are in the same depth-tested band and `blocker` wins against
    /// `target` at `point`. The caller supplies a point inside `target` and a `blocker` its
    /// input predicate accepts. Other hits cannot make `target` win against this opaque hit.
    #[must_use]
    pub fn opaque_card_blocks(&self, target: u32, blocker: u32, point: Vec2) -> bool {
        let opaque = |index| {
            matches!(
                self.depth_card_band(index),
                Some(Band::Opaque | Band::MovingOpaque)
            )
        };
        if !opaque(target) || !opaque(blocker) {
            return false;
        }
        let band = PaintBand::of(&self.resolved[target as usize]);
        let other = &self.resolved[blocker as usize];
        PaintBand::of(other) == band
            && Area::Quad(other.corners, other.clip).contains(point)
            && self.opaque_depth_key(blocker, point, band)
                < self.opaque_depth_key(target, point, band)
    }

    fn opaque_depth_key(
        &self,
        index: u32,
        point: Vec2,
        band: PaintBand,
    ) -> (u32, u32, Reverse<u32>) {
        let (depth, center) = self.card_depths(&self.resolved[index as usize], point, band);
        (ordered(depth), ordered(center), Reverse(index))
    }

    /// Whether `a` could be picked ahead of `b` somewhere in their overlap. Cards in the
    /// same depth-tested scene band can cross, so their center order cannot rule one out.
    #[must_use]
    pub fn may_paint_over(&self, a: u32, b: u32) -> bool {
        self.compare_paint(a, b).is_gt()
            || (a != b
                && self.depth_card_band(a).is_some()
                && self.depth_card_band(b).is_some()
                && PaintBand::of(&self.resolved[a as usize])
                    == PaintBand::of(&self.resolved[b as usize]))
    }

    /// The depth buffer value at the pointer and the projected depth of the card's origin.
    fn card_depths(&self, element: &Resolved, point: Vec2, band: PaintBand) -> (f32, f32) {
        let pose = element.pose.expect("a drawn card has a pose");
        let transform = pose.transform();
        let half = self.card * 0.5;
        let center = self.view_projection.project_point3(pose.position).z;
        let [corner, across, _, up] = element.corners;
        let (across, up, offset) = (across - corner, up - corner, point - corner);
        let area = across.perp_dot(up);
        // After the perspective divide, depth varies linearly across the screen. Use three
        // corners of the card's plane to interpolate it at the hit point.
        let depth = if area.abs() > f32::EPSILON {
            let z = |x, y| {
                self.view_projection
                    .project_point3(transform.transform_point3(glam::Vec3::new(x, y, 0.0)))
                    .z
            };
            let base = z(-half.x, -half.y);
            let horizontal = offset.perp_dot(up) / area;
            let vertical = across.perp_dot(offset) / area;
            base + horizontal * (z(half.x, -half.y) - base) + vertical * (z(-half.x, half.y) - base)
        } else {
            center
        };
        // The renderer gives the moving and resting passes separate halves of the viewport
        // depth range. Round in that range before comparing two samples.
        let minimum = if band == PaintBand::Moving { 0.0 } else { 0.5 };
        (minimum + depth * 0.5, center)
    }
}

/// A projected or laid-out region and the clip that limits it, in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Area {
    Quad([Vec2; 4], Option<Rect>),
    Rect(Rect, Option<Rect>),
}

/// Finds the frontmost candidate at `point` that `accept` wants. The visitor supplies its
/// candidates in reverse paint order and stops at the first successful test.
pub fn hit_test<T, C>(
    point: Vec2,
    visit: impl FnOnce(&dyn Fn(Area, C) -> Option<T>) -> Option<T>,
    accept: impl Fn(C) -> Option<T>,
) -> Option<T> {
    visit(&|area, candidate| area.contains(point).then(|| accept(candidate)).flatten())
}

impl Area {
    /// Whether the point lies within both the shape and its clip.
    #[must_use]
    #[inline]
    pub fn contains(self, point: Vec2) -> bool {
        match self {
            Self::Quad(corners, clip) => {
                clip.is_none_or(|clip| contains(clip, point)) && in_quad(corners, point)
            }
            Self::Rect(rect, clip) => {
                contains(rect, point) && clip.is_none_or(|clip| contains(clip, point))
            }
        }
    }

    /// Intersects a clipping node's box with the clip it inherited.
    #[must_use]
    pub fn clip(rect: Rect, inherited: Option<Rect>) -> Rect {
        let Some(clip) = inherited else {
            return rect;
        };
        let x = rect.x.max(clip.x);
        let y = rect.y.max(clip.y);
        Rect {
            x,
            y,
            width: (rect.x + rect.width).min(clip.x + clip.width) - x,
            height: (rect.y + rect.height).min(clip.y + clip.height) - y,
        }
    }
}

#[inline]
pub(crate) fn contains(rect: Rect, point: Vec2) -> bool {
    rect.width > 0.0
        && rect.height > 0.0
        && point.x >= rect.x
        && point.y >= rect.y
        && point.x <= rect.x + rect.width
        && point.y <= rect.y + rect.height
}

/// Tests a convex quadrilateral in either winding: the point is inside when every edge it is
/// not on (within `f32::EPSILON`) has it on the same side, and it is off the line of at least one
/// edge. A `NaN` cross product counts as the right-hand side, as `cross > 0.0` is false for it.
///
/// Hit tests call this tens of millions of times in one batch of interface checks, so the four
/// edges are written out and their sides gathered as bits rather than looped over with an
/// `Option`: in the `test` profile the loop cost about 150 instructions a call.
#[inline]
pub(crate) fn in_quad(corners: [Vec2; 4], point: Vec2) -> bool {
    #[inline]
    fn side(a: Vec2, b: Vec2, point: Vec2) -> u8 {
        let cross = (b - a).perp_dot(point - a);
        if cross.abs() <= f32::EPSILON {
            0
        } else if cross > 0.0 {
            1
        } else {
            2
        }
    }
    let [a, b, c, d] = corners;
    let sides = side(a, b, point) | side(b, c, point) | side(c, d, point) | side(d, a, point);
    sides == 1 || sides == 2
}
