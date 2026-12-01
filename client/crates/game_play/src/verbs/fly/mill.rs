//! The short inward arc a milled card takes between its two piles.

use glam::Vec2;
use kit_base::pose::{Pose, Shape, Spline, SplineNode};

use super::{StepIn, clamped_to_safe_area};

pub(super) fn path(step: &StepIn<'_>, from: Pose, to: Pose) -> Shape {
    let camera = step.places.camera();
    let flight = &step.verbs.fly.mill;
    let depth = camera.depth(to.position);
    let board = camera.window.size.height / 2.0;
    let start = camera.to_screen(from.position);
    let end = camera.to_screen(to.position);
    let toward_board = if start.y < board { 1.0 } else { -1.0 };
    let (corners, _) = camera.card_box(&to);
    let top = corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let foot = corners
        .iter()
        .map(|p| p.y)
        .fold(f32::NEG_INFINITY, f32::max);
    let mut apex = Pose {
        position: to.position,
        rotation: from.rotation.slerp(to.rotation, 0.5),
        scale: to.scale * flight.peak,
        ..to
    };
    let target =
        start.lerp(end, flight.across) + Vec2::Y * (toward_board * (foot - top) * flight.rise);
    camera.move_in_screen(&mut apex, target - end);
    let apex = clamped_to_safe_area(apex, camera);
    Shape::Spline(Spline::new(
        &[SplineNode {
            position: apex.position,
            rotation: apex.rotation,
            seen_scale: apex.scale / depth,
            weight: 1.0 / flight.peak,
        }],
        1.0,
        &to,
        flight.curve(),
        (false, false),
        (camera.eye, camera.axes()[2]),
    ))
}
