//! The cell grid used to measure uncovered area and press targets on an element.

use glam::Vec2;
use kit_frame::frame::{Frame, StateBits, picking::PickTable};
use kit_ui::input::{Rect, Size};

use super::{
    Shear, bounds, catches_anywhere, grid_area, intersection, is_within, redirect, within,
};

/// The cells `free_rect` and `covered` measure an element on: its box cut along the edges of
/// every box that overlaps it and can decide what a press reaches there, and then into cells no
/// larger than `CELL` points, so that the cells along a slanted edge of a card drawn in
/// perspective are small.
#[derive(Default)]
pub(super) struct Grid {
    pub(super) xs: Vec<f32>,
    pub(super) ys: Vec<f32>,
    /// The elements whose boxes overlap the element's and that can decide what a press inside
    /// its box reaches, itself among them.
    pub(super) candidates: Vec<u32>,
    /// Whether every candidate is the element or one of its descendants.
    pub(super) alone: bool,
    /// The largest width and height of a cell.
    cell: Vec2,
    /// The frame the grid's cells and boxes are measured in.
    shear: Shear,
    /// The area in `shear` coordinates that this grid covers.
    area: Rect,
    /// Precomputed hit-test and depth-plane data for `candidates`.
    pub(super) pick_table: PickTable,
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
    pub(super) fn new(frame: &Frame, index: u32, near: &[u32], shear: Shear) -> Self {
        let mut grid = Self::default();
        grid.build(frame, index, near, shear, &mut Vec::new());
        grid
    }

    /// `new`, built in this grid's buffers in place of what they held, with `overlapping` as
    /// a buffer for the elements whose boxes overlap the element's.
    pub(super) fn build(
        &mut self,
        frame: &Frame,
        index: u32,
        near: &[u32],
        shear: Shear,
        overlapping: &mut Vec<(u32, bool)>,
    ) {
        let area = if shear == Shear::NONE {
            grid_area(frame, index)
        } else {
            shear.bounds(&frame.resolved[index as usize])
        };
        self.build_candidates(frame, index, near, area, shear, overlapping);
        self.build_cells(frame, index, area, near.len(), shear);
    }

    /// Finds the candidates that can decide a press inside `area` without cutting cells yet.
    pub(super) fn build_candidates(
        &mut self,
        frame: &Frame,
        index: u32,
        near: &[u32],
        area: Rect,
        shear: Shear,
        overlapping: &mut Vec<(u32, bool)>,
    ) {
        self.xs.clear();
        self.ys.clear();
        let box_of = |other: u32| shear.bounds(&frame.resolved[other as usize]);
        overlapping.clear();
        let mut lowest = index;
        for &other in near {
            if other != index && intersection(area, box_of(other)).is_none() {
                continue;
            }
            let inside = is_within(frame, other, index);
            if inside && frame.compare_paint(lowest, other).is_gt() {
                lowest = other;
            }
            overlapping.push((other, inside));
        }
        self.candidates.clear();
        self.candidates.reserve(overlapping.len() + 1);
        let mut alone = true;
        for &(other, inside) in &*overlapping {
            if !inside && !frame.may_paint_over(other, lowest) {
                continue;
            }
            alone &= inside;
            self.candidates.push(other);
        }
        if self.candidates.binary_search(&index).is_err() {
            // An element with an empty area overlaps nothing, itself included.
            self.candidates.push(index);
            self.candidates.sort_unstable();
        }
        self.candidates
            .sort_unstable_by(|&a, &b| frame.compare_paint(b, a));
        self.alone = alone;
        self.shear = shear;
        self.area = area;
    }

    /// Whether `index` is unobstructed inside `area` so the entire `area` is free without
    /// testing individual cells.
    pub(super) fn clear_whole(&self, frame: &Frame, index: u32, area: Rect) -> bool {
        let element = &frame.resolved[index as usize];
        if !self.alone || !catches_anywhere(element) || area.width <= 0.0 || area.height <= 0.0 {
            return false;
        }
        if self
            .candidates
            .iter()
            .any(|&other| frame.resolved[other as usize].state.has(StateBits::SHOWN))
        {
            return false;
        }
        let inset = 0.01_f32.min(area.width / 4.0).min(area.height / 4.0);
        let (left, right) = (area.x + inset, area.x + area.width - inset);
        let (top, bottom) = (area.y + inset, area.y + area.height - inset);
        [
            Vec2::new(left, top),
            Vec2::new(right, top),
            Vec2::new(right, bottom),
            Vec2::new(left, bottom),
        ]
        .into_iter()
        .all(|point| within(element, point))
    }

    /// Cuts `area` into cells along `CELL` and the edges of the surviving `pick_table` entries
    /// (when specialized), skipping candidates already proved strictly behind `index`.
    pub(super) fn build_cells_from_pick_table(
        &mut self,
        frame: &Frame,
        index: u32,
        area: Rect,
        shear: Shear,
    ) {
        let box_of = |other: u32| shear.bounds(&frame.resolved[other as usize]);
        let room = MOST_CUTS as usize + 1 + 2 * self.candidates.len() + 4;
        let Self {
            xs,
            ys,
            candidates,
            pick_table,
            ..
        } = self;
        let mut cell = Vec2::ZERO;
        for (edges, start, length, side) in [
            (&mut *xs, area.x, area.width, &mut cell.x),
            (&mut *ys, area.y, area.height, &mut cell.y),
        ] {
            edges.clear();
            edges.reserve(room);
            let cuts = (length / CELL).ceil().clamp(1.0, MOST_CUTS) as u32;
            edges.extend((0..=cuts).map(|cut| start + length * cut as f32 / cuts as f32));
            *side = length / cuts as f32;
        }
        let mut add_edges = |other: u32| {
            if other == index {
                return;
            }
            if let Some(shared) = intersection(area, box_of(other)) {
                xs.extend([shared.x, shared.x + shared.width]);
                ys.extend([shared.y, shared.y + shared.height]);
            }
        };
        if pick_table.can_fast_path() {
            for other in pick_table.indices() {
                add_edges(other);
            }
        } else {
            for &other in &*candidates {
                add_edges(other);
            }
        }
        if shear != Shear::NONE {
            for corner in frame.resolved[index as usize].corners {
                xs.push(corner.x - shear.lean * corner.y);
                ys.push(corner.y);
            }
        }
        for edges in [xs, ys] {
            edges.sort_by(f32::total_cmp);
            edges.dedup_by(|a, b| (*a - *b).abs() < 0.001);
        }
        self.cell = cell;
    }

    /// Cuts `area` into cells along `CELL` and the edges of `candidates`.
    pub(super) fn build_cells(
        &mut self,
        frame: &Frame,
        index: u32,
        area: Rect,
        near_len: usize,
        shear: Shear,
    ) {
        let box_of = |other: u32| shear.bounds(&frame.resolved[other as usize]);
        // Room for the even cuts, two edges for each overlapping box and four leaning corners,
        // so that the edges are gathered without growing the vectors.
        let room = MOST_CUTS as usize + 1 + 2 * near_len + 4;
        let Self {
            xs, ys, candidates, ..
        } = self;
        let mut cell = Vec2::ZERO;
        for (edges, start, length, side) in [
            (&mut *xs, area.x, area.width, &mut cell.x),
            (&mut *ys, area.y, area.height, &mut cell.y),
        ] {
            edges.clear();
            edges.reserve(room);
            let cuts = (length / CELL).ceil().clamp(1.0, MOST_CUTS) as u32;
            edges.extend((0..=cuts).map(|cut| start + length * cut as f32 / cuts as f32));
            *side = length / cuts as f32;
        }
        for &other in &*candidates {
            if other == index {
                continue;
            }
            if let Some(shared) = intersection(area, box_of(other)) {
                xs.extend([shared.x, shared.x + shared.width]);
                ys.extend([shared.y, shared.y + shared.height]);
            }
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
        for edges in [xs, ys] {
            edges.sort_by(f32::total_cmp);
            edges.dedup_by(|a, b| (*a - *b).abs() < 0.001);
        }
        self.cell = cell;
    }

    /// Whether a square centred on element `index`, larger than `min` by two cells on each
    /// axis, lies inside the element and its clip and overlaps no other candidate's box except
    /// its descendants'. Then a press anywhere in it reaches the element or a descendant, and
    /// the cells wholly inside it, which `free_cells` finds free, span at least `min`: the
    /// grid would find a free rectangle that large, so it need not be built.
    pub(super) fn clear_square(&self, frame: &Frame, index: u32, min: Size) -> bool {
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
    /// first one found. `open` is a buffer for the search.
    pub(super) fn search(
        &self,
        free: &[bool],
        min: Size,
        first: bool,
        open: &mut Vec<bool>,
    ) -> Option<Rect> {
        let (columns, rows) = (self.xs.len() - 1, self.ys.len() - 1);
        let mut best: Option<(f32, Rect)> = None;
        // `open[row]` is whether every cell from `left` to `right` in that row is free. One
        // buffer serves every `left`, so a search allocates once, not once per column: focus
        // listing searches every interactive element's grid when a prompt opens.
        open.clear();
        open.resize(rows, true);
        for left in 0..columns {
            open.fill(true);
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

    /// Builds the precomputed hit-test and depth-plane table for `self.candidates` and
    /// specializes it for repeated reachability queries against `index` over `self.area`.
    pub(super) fn prepare_pick(&mut self, frame: &Frame, index: u32) {
        frame.fill_pick_table(
            self.candidates.iter().copied(),
            catches_anywhere,
            &mut self.pick_table,
        );
        let has_descendants_or_shown = self.candidates.iter().any(|&other| {
            let node = &frame.resolved[other as usize];
            catches_anywhere(node)
                && ((other != index && is_within(frame, other, index))
                    || node.state.has(StateBits::SHOWN))
        });
        let area_corners = [
            self.shear.to_screen(Vec2::new(self.area.x, self.area.y)),
            self.shear
                .to_screen(Vec2::new(self.area.x + self.area.width, self.area.y)),
            self.shear.to_screen(Vec2::new(
                self.area.x + self.area.width,
                self.area.y + self.area.height,
            )),
            self.shear
                .to_screen(Vec2::new(self.area.x, self.area.y + self.area.height)),
        ];
        self.pick_table
            .specialize_for_target(index, area_corners, has_descendants_or_shown);
    }

    /// Whether a press at `point`, in the grid's frame, reaches element `index` or one of its
    /// descendants. Requires `prepare_pick` (or `free_cells`) to have been called for this grid.
    pub(super) fn reaches(&self, frame: &Frame, index: u32, point: Vec2) -> bool {
        let point = self.shear.to_screen(point);
        if self.pick_table.can_fast_path() {
            return self.pick_table.target_reached_at(point, &mut None);
        }
        self.pick_table
            .pick(point)
            .is_some_and(|at| is_within(frame, redirect(frame, point, at), index))
    }

    /// Whether each cell is free, row by row. With `whole`, a press at the cell's centre and
    /// just inside each of its corners must reach the element; otherwise only at its centre.
    /// Written into `free` in place of what it held.
    ///
    /// Returns how many points it tested for a press, which is what the work costs.
    pub(super) fn free_cells(
        &mut self,
        frame: &Frame,
        index: u32,
        whole: bool,
        free: &mut Vec<bool>,
    ) -> u64 {
        self.prepare_pick(frame, index);
        let mut probes = 0;
        free.clear();
        free.reserve((self.xs.len() - 1) * (self.ys.len() - 1));
        if self.pick_table.can_fast_path() {
            let mut last_blocker = None;
            for ys in self.ys.windows(2) {
                for xs in self.xs.windows(2) {
                    let center = self.shear.to_screen(Vec2::new(
                        f32::midpoint(xs[0], xs[1]),
                        f32::midpoint(ys[0], ys[1]),
                    ));
                    if !whole {
                        probes += 1;
                        free.push(self.pick_table.target_reached_at(center, &mut last_blocker));
                        continue;
                    }
                    let inset = 0.01_f32
                        .min((xs[1] - xs[0]) / 4.0)
                        .min((ys[1] - ys[0]) / 4.0);
                    let (left, right) = (xs[0] + inset, xs[1] - inset);
                    let (top, bottom) = (ys[0] + inset, ys[1] - inset);
                    let corners = [
                        self.shear.to_screen(Vec2::new(left, top)),
                        self.shear.to_screen(Vec2::new(right, top)),
                        self.shear.to_screen(Vec2::new(right, bottom)),
                        self.shear.to_screen(Vec2::new(left, bottom)),
                    ];
                    let (reached, tested) =
                        self.pick_table
                            .cell_reached_whole(center, corners, &mut last_blocker);
                    probes += tested;
                    free.push(reached);
                }
            }
            return probes;
        }
        for ys in self.ys.windows(2) {
            for xs in self.xs.windows(2) {
                let center = Vec2::new(f32::midpoint(xs[0], xs[1]), f32::midpoint(ys[0], ys[1]));
                if !whole {
                    probes += 1;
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
                // A cell stops being tested at its first point a press does not reach.
                let mut tested = 0;
                let reached = points.into_iter().all(|point| {
                    tested += 1;
                    self.reaches(frame, index, point)
                });
                probes += tested;
                free.push(reached);
            }
        }
        probes
    }
}
