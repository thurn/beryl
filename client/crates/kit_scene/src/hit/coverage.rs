//! Coverage queries for listing focus targets.

use glam::Vec2;
use kit_frame::frame::{Frame, StateBits};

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
    let can_reuse_blocker = grid.candidates.iter().all(|&other| {
        let node = &frame.resolved[other as usize];
        other == index
            || !catches_anywhere(node)
            || (!is_within(frame, other, index) && !node.state.has(StateBits::SHOWN))
    });
    let mut blocked_by = None;
    let mut open = 0.0;
    for (point, area) in cells() {
        // If an opaque card blocks the next sample too, a full pick could only find the
        // same blocker or another one. Descendants must still get a chance to win.
        if can_reuse_blocker
            && blocked_by.is_some_and(|other| frame.opaque_card_blocks(index, other, point))
        {
            continue;
        }
        let picked = grid.pick(frame, point);
        if picked.is_some_and(|at| is_within(frame, redirect(frame, point, at), index)) {
            open += area;
            if 1.0 - open / inside < threshold {
                return false;
            }
        } else {
            blocked_by = picked;
        }
    }
    true
}
