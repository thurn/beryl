//! Coverage queries for listing focus targets.

use glam::Vec2;
use kit_frame::frame::Frame;

use super::{Scratch, Shear, catches_anywhere, grid_area, is_within, redirect, within};

/// Whether coverage reaches `threshold`, using the same cell centres as `covered`. Once the
/// measured exposed area exceeds the allowance, the remaining cells cannot change the result.
pub(crate) fn covered_at_least(
    frame: &Frame,
    index: u32,
    threshold: f32,
    scratch: &mut Scratch,
) -> bool {
    let area = grid_area(frame, index);
    scratch.overlaps.near_into(area, &mut scratch.near);
    scratch.grid.build_candidates(
        frame,
        index,
        &scratch.near,
        area,
        Shear::NONE,
        &mut scratch.overlapping,
    );
    let element = &frame.resolved[index as usize];
    if scratch.grid.alone && catches_anywhere(element) {
        return 0.0 >= threshold;
    }
    scratch.grid.prepare_pick(frame, index);
    if let Some(covered) = fast_coverage(element, area, threshold, &scratch.grid.pick_table) {
        return covered;
    }
    scratch
        .grid
        .build_cells_from_pick_table(frame, index, area, Shear::NONE);
    let grid = &scratch.grid;
    let cells = || {
        grid.ys.windows(2).flat_map(|ys| {
            grid.xs.windows(2).filter_map(move |xs| {
                let point = Vec2::new(f32::midpoint(xs[0], xs[1]), f32::midpoint(ys[0], ys[1]));
                within(element, point).then_some((point, (xs[1] - xs[0]) * (ys[1] - ys[0])))
            })
        })
    };
    let inside: f32 = cells().map(|(_, area)| area).sum();
    if inside <= 0.0 {
        return 0.0 >= threshold;
    }
    let mut open = 0.0;
    if grid.pick_table.can_fast_path() {
        let mut last_blocker = None;
        for (point, area) in cells() {
            if grid.pick_table.target_reached_at(point, &mut last_blocker) {
                open += area;
                if 1.0 - open / inside < threshold {
                    return false;
                }
            }
        }
        return true;
    }
    for (point, area) in cells() {
        let picked = grid.pick_table.pick(point);
        if picked.is_some_and(|at| is_within(frame, redirect(frame, point, at), index)) {
            open += area;
            if 1.0 - open / inside < threshold {
                return false;
            }
        }
    }
    true
}

/// Decides `covered_at_least` in O(1) from the specialized pick table when the result is
/// unambiguous without cutting a cell grid.
fn fast_coverage(
    element: &kit_frame::frame::Resolved,
    area: kit_ui::input::Rect,
    threshold: f32,
    pick_table: &kit_frame::frame::picking::PickTable,
) -> Option<bool> {
    if pick_table.target_unblocked() {
        return Some(0.0 >= threshold);
    }
    if area.width <= 0.0 || area.height <= 0.0 {
        return None;
    }
    let area_corners = [
        Vec2::new(area.x, area.y),
        Vec2::new(area.x + area.width, area.y),
        Vec2::new(area.x + area.width, area.y + area.height),
        Vec2::new(area.x, area.y + area.height),
    ];
    if pick_table.single_blocker_covers(element.corners)
        || pick_table.single_blocker_covers(area_corners)
    {
        let centre = Vec2::new(area.x + area.width * 0.5, area.y + area.height * 0.5);
        if within(element, centre) {
            return Some(1.0 >= threshold);
        }
    }
    // Conservative O(1) area bounds when `element` is unclipped. The 0.05 margin keeps
    // discrete cell-centre sampling at the boundary from ever disagreeing with the fast path.
    let unclipped = element.clip.is_none_or(|clip| {
        let b = super::bounds(element);
        clip.x <= b.x
            && clip.y <= b.y
            && clip.x + clip.width >= b.x + b.width
            && clip.y + clip.height >= b.y + b.height
    });
    if !unclipped || !pick_table.can_fast_path() {
        return None;
    }
    let c = element.corners;
    let elem_area = f32::midpoint(
        (c[1] - c[0]).perp_dot(c[2] - c[0]).abs(),
        (c[2] - c[0]).perp_dot(c[3] - c[0]).abs(),
    );
    if elem_area <= 0.0 {
        return None;
    }
    if threshold > 0.05
        && pick_table.max_blocker_overlap_area(area) < (threshold - 0.05) * elem_area
    {
        return Some(false);
    }
    let single = pick_table.max_single_blocker_area(area);
    let max_uncovered = (area.width * area.height - single).max(0.0);
    if threshold < 0.95 && max_uncovered < (1.0 - threshold - 0.05) * elem_area {
        return Some(true);
    }
    None
}
