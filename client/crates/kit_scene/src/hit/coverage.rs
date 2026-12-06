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
    scratch
        .grid
        .build_cells(frame, index, area, scratch.near.len(), Shear::NONE);
    scratch.grid.prepare_pick(frame, index);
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
