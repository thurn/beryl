//! An ordered row of pre-grouped items. The profile can center the whole row when it fits,
//! reserve a right landing edge for hidden items, and link its scale to neighboring rows.

use glam::Vec2;
use kit_base::geometry::{GroupWindow, ScrollAxis};

use super::{Camera, Edge};

mod anchor;
mod strip;
mod viewport;

/// The share of its exact fit a row's scale takes (`Row::fit`), leaving room for rounding.
const FIT_MARGIN: f32 = 0.9999;

/// An item tucked under the face of a group.
pub struct Tuck {
    pub key: usize,
    pub width: f32,
    pub edge: Edge,
    /// Whether the group face supplies the touch target for this item.
    pub shares_target: bool,
}

/// A group with one face, any identical copies behind it, and items tucked under it.
pub struct Group {
    pub width: f32,
    /// Number of identical items, including the face.
    pub copies: usize,
    /// The change from a group outside this class to one inside it can use a wider gap.
    pub gap_class: bool,
    /// Preferred centre along the row when the groups all fit without overlap.
    pub anchor: Option<f32>,
    pub tucks: Vec<Tuck>,
    /// Distance each tuck rises in the plane per step from the face.
    pub tuck_rise: f32,
}

/// An item of a group, in back-to-front order when emitted by the solver.
pub enum Member {
    Copy(usize),
    Tuck(usize),
}

/// The pose components of one arranged item. The caller supplies the row plane and the
/// item's orientation in that plane.
pub struct Placed {
    pub group: usize,
    pub member: Member,
    pub centre: Vec2,
    pub layer: usize,
    pub visible: bool,
    /// The size of the pile on its face, 0 on items sharing the face's target,
    /// and 1 on tucks with their own target.
    pub copies: usize,
    /// Whether the row lays it partly over or under another item on purpose: a copy behind a
    /// pile's face, a tucked item, or any item of a row too crowded to fit side by side.
    pub overlapped: bool,
}

/// A scroll window and the number of primary items off either end.
pub struct Window {
    pub scroll: GroupWindow,
    pub before: usize,
    pub after: usize,
}

/// Why a row used its overflow window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Decision {
    pub full_width: f32,
    pub available_width: f32,
    pub press_points: f32,
    pub overflow: bool,
    pub pile_groups: usize,
}

/// Left and right edges and optional centre for an ordered row, in its local millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    left: f32,
    right: f32,
    centre: Option<f32>,
    strip: f32,
    limit: f32,
    gap: f32,
    class_gap: f32,
    pile_step: Vec2,
    tuck_step: f32,
}

impl Row {
    /// Fit the row's exposed strip to the camera once, before measuring or placing its groups.
    /// `depth` is the shortest face's extent perpendicular to the row.
    #[must_use]
    pub fn new(
        [left, right]: [f32; 2],
        centre: Option<f32>,
        y: f32,
        camera: &Camera,
        (depth, press_points): (f32, f32),
    ) -> Self {
        Self {
            left,
            right,
            centre,
            strip: strip::least_strip(camera, [left, right], y, depth, press_points),
            limit: right,
            gap: 0.0,
            class_gap: 0.0,
            pile_step: Vec2::ZERO,
            tuck_step: 0.0,
        }
    }

    /// Set the ordinary and class-transition gaps, offsets behind a face, and farthest
    /// right edge an item outside the scroll window may rest at.
    #[must_use]
    pub fn with_spacing(
        self,
        (gap, class_gap): (f32, f32),
        pile_step: Vec2,
        tuck_step: f32,
        limit: f32,
    ) -> Self {
        Self {
            limit,
            gap,
            class_gap,
            pile_step,
            tuck_step,
            ..self
        }
    }

    /// Express the row in units before the display scale is applied to its items.
    #[must_use]
    pub fn at_scale(self, scale: f32) -> Self {
        Self {
            right: self.unscaled(self.right, scale),
            centre: self.centre.map(|centre| self.unscaled(centre, scale)),
            strip: self.strip / scale,
            limit: self.unscaled(self.limit, scale),
            ..self
        }
    }

    /// Convert a table coordinate to the row's local coordinate at the given display scale.
    #[must_use]
    pub fn unscaled(self, x: f32, scale: f32) -> f32 {
        self.left + (x - self.left) / scale
    }

    fn room(self) -> f32 {
        self.right - self.left
    }

    fn start(self, width: f32) -> f32 {
        self.centre.map_or(self.left, |centre| {
            (centre - width / 2.0)
                .min(self.right - width)
                .max(self.left)
        })
    }

    fn gap_between(self, before: bool, after: bool) -> f32 {
        if !before && after {
            self.class_gap
        } else {
            self.gap
        }
    }

    /// The proportion of its requested width the row has room for, a hair under the exact
    /// proportion (`FIT_MARGIN`): measured again at exactly that scale, rounding could leave
    /// the groups a fraction of a millimetre wider than the row, and the row would overlap them.
    #[must_use]
    pub fn fit(self, groups: impl IntoIterator<Item = Group>) -> f32 {
        let (mut widths, mut gaps) = (0.0, 0.0);
        let mut previous = None;
        for group in groups {
            widths += Pack::new(&group, self).width;
            if let Some(class) = previous {
                gaps += self.gap_between(class, group.gap_class);
            }
            previous = Some(group.gap_class);
        }
        let width = widths + gaps;
        if width > 0.0 {
            self.room() / width * FIT_MARGIN
        } else {
            1.0
        }
    }

    fn full_width(self, groups: &[Group], widths: impl Iterator<Item = f32>) -> f32 {
        widths.sum::<f32>()
            + groups
                .windows(2)
                .map(|pair| self.gap_between(pair[0].gap_class, pair[1].gap_class))
                .sum::<f32>()
    }
}

/// Both the smallest scale this row will take and the smallest scale it can demand
/// of the other rows. A value of zero allows the row to demand its whole fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleLimit {
    pub minimum: f32,
    pub shared_minimum: f32,
}

/// The rows with no independent floor follow the shared scale. A row with a floor of its own
/// may shrink further when it needs room, while its pull on the shared scale stops at
/// `shared_minimum`.
#[must_use]
pub fn linked_scales<const SIDES: usize, const ROWS: usize>(
    fits: [[f32; ROWS]; SIDES],
    minimum_shared: f32,
    limits: [Option<ScaleLimit>; ROWS],
) -> [[f32; ROWS]; SIDES] {
    let shared = fits
        .iter()
        .flat_map(|side| side.iter().zip(limits))
        .fold(1.0_f32, |shared, (&fit, limit)| {
            shared.min(limit.map_or(fit, |limit| fit.max(limit.shared_minimum)))
        })
        .max(minimum_shared);
    fits.map(|side| {
        std::array::from_fn(|i| {
            limits[i].map_or(shared, |limit| shared.min(side[i]).max(limit.minimum))
        })
    })
}

struct Pack {
    width: f32,
    left_peek: f32,
    tuck_steps: [f32; 2],
    full_advance: bool,
}

impl Pack {
    fn new(group: &Group, row: Row) -> Self {
        let pile = row.pile_step.x * gaps(group.copies);
        let width = group.width + pile;
        if group.tucks.is_empty() {
            return Self {
                width,
                left_peek: 0.0,
                tuck_steps: [0.0; 2],
                full_advance: false,
            };
        }
        let peek = |step, edge| {
            group
                .tucks
                .iter()
                .filter(|tuck| tuck.edge == edge)
                .enumerate()
                .map(|(i, tuck)| (i + 1) as f32 * step + (tuck.width - group.width) / 2.0)
                .fold(0.0, f32::max)
        };
        // A tuck with its own target needs an exposed strip even if it is narrower than
        // the face. A tuck that shares the face's target uses the visual offset alone.
        let narrower = group
            .tucks
            .iter()
            .filter(|tuck| !tuck.shares_target)
            .map(|tuck| (group.width - tuck.width) / 2.0)
            .fold(0.0, f32::max);
        let preferred = [Edge::Start, Edge::End].map(|edge| {
            if group
                .tucks
                .iter()
                .any(|tuck| tuck.edge == edge && !tuck.shares_target)
            {
                row.tuck_step.max(row.strip + narrower)
            } else {
                row.tuck_step
            }
        });
        let width_at = |[left, right]: [f32; 2]| {
            peek(left, Edge::Start) + group.width + pile.max(peek(right, Edge::End))
        };
        let tuck_steps = if width_at(preferred) <= row.room() {
            preferred
        } else {
            // Start with the widest spread that fits. Projection still has to prove that
            // each pressable tuck can be reached at this spacing.
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..12 {
                let middle = f32::midpoint(low, high);
                if width_at(preferred.map(|step| step * middle)) <= row.room() {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            preferred.map(|step| step * low)
        };
        let left_peek = peek(tuck_steps[0], Edge::Start);
        Self {
            width: width_at(tuck_steps),
            left_peek,
            tuck_steps,
            // The next face would cover the exposed edges on this side first.
            full_advance: group.tucks.iter().any(|tuck| tuck.edge == Edge::End),
        }
    }

    fn place(
        &self,
        group: &Group,
        index: usize,
        row: Row,
        left: f32,
        (visible, layer, crowded): (bool, &mut usize, bool),
        placed: &mut impl FnMut(Placed),
    ) {
        let face = left + self.left_peek + group.width / 2.0;
        let mut emit = |member, centre, copies| {
            let overlapped = crowded || !matches!(member, Member::Copy(0));
            placed(Placed {
                group: index,
                member,
                centre,
                layer: *layer,
                visible,
                copies,
                overlapped,
            });
            *layer += 1;
        };
        for copy in (1..group.copies).rev() {
            emit(
                Member::Copy(copy),
                Vec2::new(face, 0.0) + row.pile_step * copy as f32,
                0,
            );
        }
        for ((edge, sign), step) in [(Edge::Start, -1.0), (Edge::End, 1.0)]
            .into_iter()
            .zip(self.tuck_steps)
        {
            let on_edge = |tuck: &&Tuck| tuck.edge == edge;
            let count = group.tucks.iter().filter(on_edge).count();
            for (index, tuck) in group.tucks.iter().rev().filter(on_edge).enumerate() {
                let reach = (count - index) as f32;
                emit(
                    Member::Tuck(tuck.key),
                    Vec2::new(face + sign * reach * step, reach * group.tuck_rise),
                    usize::from(!tuck.shares_target),
                );
            }
        }
        emit(Member::Copy(0), Vec2::new(face, 0.0), group.copies);
    }
}

fn gaps(count: usize) -> f32 {
    count.saturating_sub(1) as f32
}

/// The projected card corners, in perimeter order, and whether a press must reach the card.
pub type Projection = ([Vec2; 4], bool);

/// Arrange the row, starting the scroll window at `offset` fitting groups if it does not fit.
/// The caller projects placements with the same card poses it draws. All items get rests,
/// including those off either end.
pub fn arrange(
    row: Row,
    groups: &[Group],
    offset: usize,
    (camera, press_points): (&Camera, f32),
    project: impl Fn(&Placed) -> Projection,
    mut placed: impl FnMut(Placed),
) -> Window {
    arrange_inspected(
        row,
        groups,
        offset,
        (camera, press_points),
        project,
        &mut placed,
        None,
    )
}

/// Arranges the row and optionally records the inputs and result of its full-size fit.
pub fn arrange_inspected(
    row: Row,
    groups: &[Group],
    offset: usize,
    (camera, press_points): (&Camera, f32),
    project: impl Fn(&Placed) -> Projection,
    mut placed: impl FnMut(Placed),
    decision: Option<&mut Decision>,
) -> Window {
    let packs: Vec<Pack> = groups.iter().map(|group| Pack::new(group, row)).collect();
    let full = row.full_width(groups, packs.iter().map(|pack| pack.width));
    let layout = viewport::Layout::new(row, groups, &packs, (camera, press_points), &project);
    let fits = (full <= row.room() || groups.is_empty()) && layout.full(full, &mut placed);
    if let Some(decision) = decision {
        *decision = Decision {
            full_width: full,
            available_width: row.room(),
            press_points,
            overflow: !fits,
            pile_groups: groups.iter().filter(|group| group.copies > 1).count(),
        };
    }
    if fits {
        Window {
            scroll: GroupWindow {
                first: 0,
                shown: groups.len(),
                last: 0,
                axis: ScrollAxis::Horizontal,
            },
            before: 0,
            after: 0,
        }
    } else {
        layout.overflow(offset, &mut placed)
    }
}
