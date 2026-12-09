//! Point-in-quadrilateral tests (`Area::Quad`). Hit testing asks this of tens of millions of
//! points in one batch of interface checks, so its implementation is written for speed. These
//! tests hold it to the plain definition below, point for point, including points on an edge
//! within `f32::EPSILON`, degenerate quadrilaterals and `NaN`, so that a faster version can never
//! change which element a press reaches.

use glam::Vec2;
use kit_frame::frame::picking::Area;

/// The definition: the point is inside when every edge it is not on (within `f32::EPSILON`) has
/// it on the same side, and it is off the line of at least one edge. `NaN` compares as the
/// right-hand side, as `cross > 0.0` is false for it.
fn reference(corners: [Vec2; 4], point: Vec2) -> bool {
    let mut side = None;
    for index in 0..4 {
        let a = corners[index];
        let b = corners[(index + 1) % 4];
        let cross = (b - a).perp_dot(point - a);
        if cross.abs() <= f32::EPSILON {
            continue;
        }
        let left = cross > 0.0;
        if *side.get_or_insert(left) != left {
            return false;
        }
    }
    side.is_some()
}

fn quads() -> Vec<[Vec2; 4]> {
    let v = Vec2::new;
    let square = [v(10.0, 10.0), v(30.0, 10.0), v(30.0, 30.0), v(10.0, 30.0)];
    let mut reversed = square;
    reversed.reverse();
    vec![
        square,
        reversed,
        // A card leaning back on the table, as the camera projects it.
        [v(12.5, 8.0), v(31.25, 9.5), v(28.0, 33.75), v(9.0, 31.0)],
        // Every corner at one point, and every corner on one line.
        [v(20.0, 20.0); 4],
        [v(10.0, 10.0), v(20.0, 20.0), v(30.0, 30.0), v(40.0, 40.0)],
        // A corner that is `NaN`.
        [
            v(10.0, 10.0),
            v(f32::NAN, 10.0),
            v(30.0, 30.0),
            v(10.0, 30.0),
        ],
    ]
}

#[test]
fn a_quad_contains_what_the_definition_says_it_does() {
    let mut points = Vec::new();
    // Every quarter point across and around the quadrilaterals, which puts many points exactly
    // on edges and corners.
    for x in 0..=180 {
        for y in 0..=180 {
            points.push(Vec2::new(x as f32 / 4.0, y as f32 / 4.0));
        }
    }
    // Points a hair either side of an edge, and points that are not numbers.
    for offset in [f32::EPSILON, -f32::EPSILON, 1e-6, -1e-6, 1e-4, -1e-4] {
        points.push(Vec2::new(20.0, 10.0 + offset));
        points.push(Vec2::new(30.0 + offset, 20.0));
    }
    points.push(Vec2::new(f32::NAN, 20.0));
    points.push(Vec2::new(20.0, f32::INFINITY));
    for corners in quads() {
        for &point in &points {
            assert_eq!(
                Area::Quad(corners, None).contains(point),
                reference(corners, point),
                "{corners:?} at {point:?}"
            );
        }
    }
}
