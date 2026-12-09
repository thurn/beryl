//! Precomputed candidate tables for repeated hit-grid probes and scene snapshots for focus
//! listing reuse.

use std::cmp::{Ordering, Reverse};

use glam::{Mat4, Vec2};
use kit_base::geometry::Rect;

use crate::frame::{Band, ElementId, Frame, Lifted, PaintBand, Resolved, order::ordered};

/// Margin added to a candidate's screen bounding box so points within `in_quad`'s `f32::EPSILON`
/// edge tolerance are never rejected before the quad test.
const AABB_SLACK: f32 = 1e-3;

/// Margin between two linear depth planes across a grid's corners before one is classified as
/// strictly in front of or behind the other everywhere inside the grid.
const DEPTH_EPS: f32 = 1e-5;

/// Snapshot of the `Frame` fields that hit testing and focus listing read, used to skip
/// re-listing focus targets when consecutive frames have the same scene.
#[derive(Default)]
pub struct PickingSnapshot {
    valid: bool,
    card: Vec2,
    view_projection: Mat4,
    resolved: Vec<Resolved>,
    shows: Vec<(u32, ElementId)>,
    lifted: Vec<Lifted>,
    nodes: Vec<u64>,
    card_bands: Vec<Option<Band>>,
}

/// Precomputed linear depth plane of one drawn card, giving bit-for-bit identical depth samples
/// to `Frame::card_depths` without re-projecting 3D corners on every point.
#[derive(Clone, Copy, Debug)]
struct DepthPlane {
    corner: Vec2,
    across: Vec2,
    up: Vec2,
    area: f32,
    base: f32,
    dz_h: f32,
    dz_v: f32,
    minimum: f32,
    ordered_center: u32,
    sloped: bool,
}

impl DepthPlane {
    #[inline]
    fn depth(&self, point: Vec2) -> f32 {
        let depth = if self.sloped {
            let offset = point - self.corner;
            let horizontal = offset.perp_dot(self.up) / self.area;
            let vertical = self.across.perp_dot(offset) / self.area;
            self.base + horizontal * self.dz_h + vertical * self.dz_v
        } else {
            self.base
        };
        self.minimum + depth * 0.5
    }

    #[inline]
    fn opaque_key(&self, index: u32, point: Vec2) -> (u32, u32, Reverse<u32>) {
        (
            ordered(self.depth(point)),
            self.ordered_center,
            Reverse(index),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation {
    Target,
    /// Guaranteed to beat the target wherever this candidate contains the point inside the grid.
    BlocksTarget,
    /// May win or lose depending on the point's exact depth comparison.
    Crossing,
}

#[derive(Clone, Copy, Debug)]
struct PickEntry {
    index: u32,
    corners: [Vec2; 4],
    clip: Option<Rect>,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    paint_band: PaintBand,
    card_band: Option<Band>,
    plane: Option<DepthPlane>,
    relation: Relation,
}

impl PickEntry {
    /// Whether `point` is in the entry's quadrilateral and clip, as `Area::Quad` says, after a
    /// test of its bounding box. `pick` calls this tens of millions of times in one batch of
    /// interface checks. Testing the clip and the quadrilateral directly costs far fewer
    /// instructions in the `test` profile than building an `Area` and calling its `contains`.
    #[inline]
    fn contains(&self, point: Vec2) -> bool {
        point.x >= self.min_x
            && point.x <= self.max_x
            && point.y >= self.min_y
            && point.y <= self.max_y
            && self.clip.is_none_or(|clip| super::contains(clip, point))
            && super::in_quad(self.corners, point)
    }

    #[inline]
    fn overlaps_box(&self, min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> bool {
        self.max_x >= min_x && self.min_x <= max_x && self.max_y >= min_y && self.min_y <= max_y
    }
}

#[inline]
fn is_opaque(band: Band) -> bool {
    matches!(band, Band::Opaque | Band::MovingOpaque)
}

/// Precomputed candidate table for repeated point picks on one element's hit grid.
#[derive(Default)]
pub struct PickTable {
    entries: Vec<PickEntry>,
    target_pos: Option<usize>,
    can_fast_path: bool,
    any_crossing: bool,
}

impl Frame {
    /// Precomputes hit-test and depth-plane data for a subset of nodes in front-to-back paint
    /// order into `table`, reusing its buffer.
    pub fn fill_pick_table(
        &self,
        front_first: impl Iterator<Item = u32>,
        accepts: impl Fn(&Resolved) -> bool,
        table: &mut PickTable,
    ) {
        table.entries.clear();
        table.target_pos = None;
        table.can_fast_path = false;
        table.any_crossing = false;
        for index in front_first {
            let element = &self.resolved[index as usize];
            if !accepts(element) {
                continue;
            }
            if let Some(clip) = element.clip
                && (clip.width <= 0.0 || clip.height <= 0.0)
            {
                continue;
            }
            let min = element
                .corners
                .into_iter()
                .fold(element.corners[0], Vec2::min);
            let max = element
                .corners
                .into_iter()
                .fold(element.corners[0], Vec2::max);
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (
                min.x - AABB_SLACK,
                min.y - AABB_SLACK,
                max.x + AABB_SLACK,
                max.y + AABB_SLACK,
            );
            if let Some(clip) = element.clip {
                min_x = min_x.max(clip.x);
                min_y = min_y.max(clip.y);
                max_x = max_x.min(clip.x + clip.width);
                max_y = max_y.min(clip.y + clip.height);
                if min_x > max_x || min_y > max_y {
                    continue;
                }
            }
            let paint_band = PaintBand::of(element);
            let card_band = self.depth_card_band(index);
            let plane = card_band.map(|_| self.depth_plane(element, paint_band));
            table.entries.push(PickEntry {
                index,
                corners: element.corners,
                clip: element.clip,
                min_x,
                min_y,
                max_x,
                max_y,
                paint_band,
                card_band,
                plane,
                relation: Relation::Crossing,
            });
        }
    }

    /// Precomputes the linear screen-space depth plane for a drawn card.
    fn depth_plane(&self, element: &Resolved, band: PaintBand) -> DepthPlane {
        let pose = element.pose.expect("a drawn card has a pose");
        let transform = pose.transform();
        let half = self.card * 0.5;
        let center = self.view_projection.project_point3(pose.position).z;
        let [corner, across, _, up] = element.corners;
        let (across, up) = (across - corner, up - corner);
        let area = across.perp_dot(up);
        let sloped = area.abs() > f32::EPSILON;
        let (base, dz_h, dz_v) = if sloped {
            let z = |x, y| {
                self.view_projection
                    .project_point3(transform.transform_point3(glam::Vec3::new(x, y, 0.0)))
                    .z
            };
            let base = z(-half.x, -half.y);
            (base, z(half.x, -half.y) - base, z(-half.x, half.y) - base)
        } else {
            (center, 0.0, 0.0)
        };
        let minimum = if band == PaintBand::Moving { 0.0 } else { 0.5 };
        DepthPlane {
            corner,
            across,
            up,
            area,
            base,
            dz_h,
            dz_v,
            minimum,
            ordered_center: ordered(center),
            sloped,
        }
    }

    /// Whether every field that picking and focus listing depend on matches `snapshot`.
    #[must_use]
    pub fn matches_picking(&self, snapshot: &PickingSnapshot) -> bool {
        snapshot.valid
            && self.card == snapshot.card
            && self.view_projection == snapshot.view_projection
            && self.resolved == snapshot.resolved
            && self.shows == snapshot.shows
            && self.lifted == snapshot.lifted
            && self.scratch.nodes == snapshot.nodes
            && self.scratch.card_bands == snapshot.card_bands
    }

    /// Copies the fields that picking and focus listing depend on into `snapshot`, reusing its
    /// buffers.
    pub fn capture_picking(&self, snapshot: &mut PickingSnapshot) {
        snapshot.valid = true;
        snapshot.card = self.card;
        snapshot.view_projection = self.view_projection;
        snapshot.resolved.clear();
        snapshot.resolved.extend_from_slice(&self.resolved);
        snapshot.shows.clear();
        snapshot.shows.extend_from_slice(&self.shows);
        snapshot.lifted.clear();
        snapshot.lifted.extend_from_slice(&self.lifted);
        snapshot.nodes.clear();
        snapshot.nodes.extend_from_slice(&self.scratch.nodes);
        snapshot.card_bands.clear();
        snapshot
            .card_bands
            .extend_from_slice(&self.scratch.card_bands);
    }
}

impl PickTable {
    /// Whether the target-specialized fast paths are active (no catching descendants and no
    /// `StateBits::SHOWN` candidates).
    #[must_use]
    pub fn can_fast_path(&self) -> bool {
        self.can_fast_path
    }

    /// Whether the specialized table proved the target catches presses and has zero candidates
    /// that can block it anywhere inside the grid.
    #[must_use]
    pub fn target_unblocked(&self) -> bool {
        self.can_fast_path && self.target_pos.is_some() && self.entries.len() == 1
    }

    /// Whether any guaranteed blocker in the specialized table contains every corner of a convex
    /// polygon, proving that the entire polygon is covered.
    #[must_use]
    pub fn single_blocker_covers(&self, corners: [Vec2; 4]) -> bool {
        self.can_fast_path
            && self.entries.iter().any(|entry| {
                entry.relation == Relation::BlocksTarget
                    && corners.iter().all(|&corner| entry.contains(corner))
            })
    }

    /// Upper bound on the area of `area` that all non-target entries in the specialized table can
    /// cover combined, computed from their padded bounding boxes.
    #[must_use]
    pub fn max_blocker_overlap_area(&self, area: Rect) -> f32 {
        if !self.can_fast_path {
            return f32::INFINITY;
        }
        let (ax0, ay0) = (area.x, area.y);
        let (ax1, ay1) = (area.x + area.width, area.y + area.height);
        let mut total = 0.0;
        for entry in &self.entries {
            if entry.relation == Relation::Target {
                continue;
            }
            let x0 = ax0.max(entry.min_x);
            let y0 = ay0.max(entry.min_y);
            let x1 = ax1.min(entry.max_x);
            let y1 = ay1.min(entry.max_y);
            if x1 > x0 && y1 > y0 {
                total += (x1 - x0) * (y1 - y0);
            }
        }
        total
    }

    /// Lower bound on the area of `area` covered by a single guaranteed blocker in the
    /// specialized table, using an axis-aligned rectangle verified to lie wholly inside that
    /// blocker.
    #[must_use]
    pub fn max_single_blocker_area(&self, area: Rect) -> f32 {
        if !self.can_fast_path {
            return 0.0;
        }
        let (ax0, ay0) = (area.x, area.y);
        let (ax1, ay1) = (area.x + area.width, area.y + area.height);
        let mut best = 0.0_f32;
        for entry in &self.entries {
            if entry.relation != Relation::BlocksTarget {
                continue;
            }
            // Inner axis-aligned rectangle of the blocker's quad (and clip, if any).
            let c = entry.corners;
            let mut bx0 = c[0].x.max(c[3].x);
            let mut bx1 = c[1].x.min(c[2].x);
            let mut by0 = c[0].y.max(c[1].y);
            let mut by1 = c[2].y.min(c[3].y);
            if let Some(clip) = entry.clip {
                bx0 = bx0.max(clip.x);
                by0 = by0.max(clip.y);
                bx1 = bx1.min(clip.x + clip.width);
                by1 = by1.min(clip.y + clip.height);
            }
            let x0 = ax0.max(bx0);
            let y0 = ay0.max(by0);
            let x1 = ax1.min(bx1);
            let y1 = ay1.min(by1);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let covered = (x1 - x0) * (y1 - y0);
            if covered <= best {
                continue;
            }
            let rect_corners = [
                Vec2::new(x0, y0),
                Vec2::new(x1, y0),
                Vec2::new(x1, y1),
                Vec2::new(x0, y1),
            ];
            if rect_corners.iter().all(|&corner| entry.contains(corner)) {
                best = covered;
            }
        }
        best
    }

    /// The resolved element indices remaining in the table.
    pub fn indices(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.iter().map(|entry| entry.index)
    }

    /// Specializes the table for repeated "does a press reach `target`?" queries inside the
    /// convex quad `area_corners`. Removes candidates that are strictly behind `target` at all
    /// four corners and marks guaranteed blockers when `has_descendants_or_shown` is false.
    pub fn specialize_for_target(
        &mut self,
        target: u32,
        area_corners: [Vec2; 4],
        has_descendants_or_shown: bool,
    ) {
        self.target_pos = None;
        self.can_fast_path = false;
        self.any_crossing = false;
        if has_descendants_or_shown {
            return;
        }
        self.can_fast_path = true;
        let Some(orig_pos) = self.entries.iter().position(|e| e.index == target) else {
            self.entries.clear();
            return;
        };
        let target_entry = self.entries[orig_pos];
        let target_opaque_plane = target_entry
            .card_band
            .filter(|&b| is_opaque(b))
            .and(target_entry.plane);
        let target_band = target_entry.paint_band;
        let target_depths = target_opaque_plane.map(|plane| area_corners.map(|c| plane.depth(c)));

        let mut write = 0;
        let mut new_target_pos = None;
        let mut any_crossing = false;
        for read in 0..self.entries.len() {
            let mut entry = self.entries[read];
            if read == orig_pos {
                entry.relation = Relation::Target;
                new_target_pos = Some(write);
                self.entries[write] = entry;
                write += 1;
                continue;
            }
            if let Some(t_depths) = target_depths {
                match entry.paint_band.cmp(&target_band) {
                    Ordering::Greater => entry.relation = Relation::BlocksTarget,
                    Ordering::Equal => {
                        if let (Some(card_band), Some(plane)) = (entry.card_band, entry.plane) {
                            let e_depths = area_corners.map(|c| plane.depth(c));
                            let all_behind = e_depths.iter().zip(&t_depths).all(|(&e, &t)| {
                                e.is_finite() && t.is_finite() && e > t + DEPTH_EPS
                            });
                            if all_behind {
                                continue;
                            }
                            let all_front = is_opaque(card_band)
                                && e_depths.iter().zip(&t_depths).all(|(&e, &t)| {
                                    e.is_finite() && t.is_finite() && e + DEPTH_EPS < t
                                });
                            entry.relation = if all_front {
                                Relation::BlocksTarget
                            } else {
                                any_crossing = true;
                                Relation::Crossing
                            };
                        } else if read < orig_pos {
                            entry.relation = Relation::BlocksTarget;
                        } else {
                            continue;
                        }
                    }
                    Ordering::Less => continue,
                }
            } else if target_entry.card_band.is_none() {
                if read < orig_pos {
                    entry.relation = Relation::BlocksTarget;
                } else {
                    continue;
                }
            } else {
                match entry.paint_band.cmp(&target_band) {
                    Ordering::Greater => entry.relation = Relation::BlocksTarget,
                    Ordering::Equal => {
                        if entry.card_band.is_some() {
                            any_crossing = true;
                            entry.relation = Relation::Crossing;
                        } else if read < orig_pos {
                            entry.relation = Relation::BlocksTarget;
                        } else {
                            continue;
                        }
                    }
                    Ordering::Less => continue,
                }
            }
            self.entries[write] = entry;
            write += 1;
        }
        self.entries.truncate(write);
        self.target_pos = new_target_pos;
        self.any_crossing = any_crossing;
    }

    /// Picks the frontmost candidate at `point` using the precomputed depth planes, matching
    /// `Frame::pick_from` bit-for-bit.
    #[must_use]
    pub fn pick(&self, point: Vec2) -> Option<u32> {
        let first_pos = self.entries.iter().position(|e| e.contains(point))?;
        let first = &self.entries[first_pos];
        let Some(first_band) = first.card_band else {
            return Some(first.index);
        };
        let band = first.paint_band;
        let rest = &self.entries[first_pos + 1..];
        let mut band_end = first_pos + 1;
        let mut second_hit = false;
        let mut written: Option<(u32, u32, Reverse<u32>)> = None;
        let mut any_blended = !is_opaque(first_band);

        for (offset, entry) in rest.iter().enumerate() {
            if entry.paint_band != band {
                break;
            }
            band_end = first_pos + 1 + offset + 1;
            let Some(card_band) = entry.card_band else {
                continue;
            };
            if !entry.contains(point) {
                continue;
            }
            if !second_hit {
                second_hit = true;
                if is_opaque(first_band) {
                    let plane = first.plane.expect("depth card has a plane");
                    written = Some(plane.opaque_key(first.index, point));
                }
            }
            if is_opaque(card_band) {
                let plane = entry.plane.expect("depth card has a plane");
                let key = plane.opaque_key(entry.index, point);
                if written.is_none_or(|best| key < best) {
                    written = Some(key);
                }
            } else {
                any_blended = true;
            }
        }
        if !second_hit {
            return Some(first.index);
        }
        if !any_blended {
            return Some(written.map_or(first.index, |(.., Reverse(index))| index));
        }
        let mut blended: Option<(Band, Reverse<u32>, u32)> = None;
        for entry in &self.entries[first_pos..band_end] {
            let Some(card_band) = entry.card_band else {
                continue;
            };
            if is_opaque(card_band) || !entry.contains(point) {
                continue;
            }
            let plane = entry.plane.expect("depth card has a plane");
            let depth = plane.depth(point);
            if written.is_none_or(|(limit, ..)| ordered(depth) <= limit) {
                let key = (card_band, Reverse(plane.ordered_center), entry.index);
                if blended.is_none_or(|best| key > best) {
                    blended = Some(key);
                }
            }
        }
        Some(blended.map_or_else(
            || written.map_or(first.index, |(.., Reverse(index))| index),
            |(.., index)| index,
        ))
    }

    /// Whether a press at `point` reaches the specialized target, updating `last_blocker` with
    /// any guaranteed blocker that covered it. Requires `self.can_fast_path()`.
    #[must_use]
    pub fn target_reached_at(&self, point: Vec2, last_blocker: &mut Option<usize>) -> bool {
        debug_assert!(self.can_fast_path);
        let Some(target_pos) = self.target_pos else {
            return false;
        };
        let target = &self.entries[target_pos];
        if !target.contains(point) {
            return false;
        }
        if self.entries.len() == 1 {
            return true;
        }
        if let Some(blocker) = *last_blocker
            && self.entries[blocker].contains(point)
        {
            return false;
        }
        if !self.any_crossing {
            for (pos, entry) in self.entries.iter().enumerate() {
                if pos != target_pos && entry.contains(point) {
                    *last_blocker = Some(pos);
                    return false;
                }
            }
            return true;
        }
        let picked = self.pick(point);
        if picked == Some(target.index) {
            return true;
        }
        if let Some(winner) = picked
            && let Some(pos) = self
                .entries
                .iter()
                .position(|e| e.index == winner && e.relation == Relation::BlocksTarget)
        {
            *last_blocker = Some(pos);
        }
        false
    }

    /// Whether a press at `center` and all four inset `corners` reaches the specialized target,
    /// returning `(reached, probes_counted)`. Requires `self.can_fast_path()`.
    #[must_use]
    pub fn cell_reached_whole(
        &self,
        center: Vec2,
        corners: [Vec2; 4],
        last_blocker: &mut Option<usize>,
    ) -> (bool, u64) {
        debug_assert!(self.can_fast_path);
        let Some(target_pos) = self.target_pos else {
            return (false, 1);
        };
        if !self.target_reached_at(center, last_blocker) {
            return (false, 1);
        }
        let target = &self.entries[target_pos];
        if !corners.iter().all(|&corner| target.contains(corner)) {
            return (false, 2);
        }
        if self.entries.len() == 1 {
            return (true, 1);
        }
        let min = corners.into_iter().fold(corners[0], Vec2::min);
        let max = corners.into_iter().fold(corners[0], Vec2::max);
        let has_crossing_in_cell = self.any_crossing
            && self.entries.iter().any(|entry| {
                entry.relation == Relation::Crossing
                    && entry.overlaps_box(min.x, min.y, max.x, max.y)
            });
        if !has_crossing_in_cell {
            for (pos, entry) in self.entries.iter().enumerate() {
                if pos == target_pos || !entry.overlaps_box(min.x, min.y, max.x, max.y) {
                    continue;
                }
                if corners.iter().any(|&corner| entry.contains(corner)) {
                    *last_blocker = Some(pos);
                    return (false, 2);
                }
            }
            return (true, 1);
        }
        let mut tested = 1_u64;
        for corner in corners {
            tested += 1;
            if !self.target_reached_at(corner, last_blocker) {
                return (false, tested);
            }
        }
        (true, tested)
    }
}
