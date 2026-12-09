//! The part of the "no overlap" interface check (docs/vellum-3d.md, "Interface checks") that
//! compares arrows with the flat layer's controls. "No overlap" otherwise compares interactive
//! elements of the flat layer with each other, and an arrow is not one of them, so it never saw
//! a targeting arrow drawn across the buttons of a prompt that lists its choices over a shaded
//! table, as a spell's arrow once ran over a catalog of basic land types. An arrow over the open
//! table may pass over its controls, such as the phase toggles, as Arena's arrows do.

use glam::Vec2;

use super::checks::{fault, subject};
use super::fault::{Context, Fault, Rule};
use super::press::pressable;
use std::cmp::Ordering;

use kit_frame::frame::{Frame, Place, Role, StateBits};
use kit_scene::hit::{visible_bounds, within};
use kit_ui::input::Rect;

/// How many points along an arrow's curve are tested against each control.
const SAMPLES: usize = 48;

/// Arrows cross no control over a shade: no point of an arrow's curve lies inside the visible
/// part of an interactive element of the flat layer that is not a card, such as a button, where a
/// panel of the flat layer drawn under that control covers both ends of the arrow, as a prompt's
/// shade covers the table. The arrow points at things the shade dims, and drawn over the
/// prompt's buttons it reads as part of the prompt. The control at either end of the arrow, such
/// as the button the pointer is on while a target is being picked, is not judged: the arrow meets
/// it on purpose. An arrow no more opaque than `context.audit.transparent` is not judged. One
/// fault names each pair once.
#[must_use]
pub fn arrow_overlap(frame: &Frame, context: &Context) -> Vec<Fault> {
    let controls: Vec<(u32, Rect)> = pressable(frame)
        .filter_map(|index| {
            let element = &frame.resolved[index as usize];
            let control = element.place == Place::Layer && element.role != Role::Card;
            control
                .then(|| visible_bounds(element))
                .flatten()
                .map(|rect| (index, rect))
        })
        .collect();
    let mut faults = Vec::new();
    if controls.is_empty() {
        return faults;
    }
    for (index, arrow) in frame.resolved.iter().enumerate() {
        if arrow.role != Role::Arrow || arrow.opacity <= context.audit.transparent {
            continue;
        }
        let points = arrow.corners;
        let (start, end) = (points[0], points[3]);
        for &(control, rect) in &controls {
            if inside(rect, start) || inside(rect, end) {
                continue;
            }
            #[expect(clippy::cast_precision_loss, reason = "a few dozen samples")]
            let crosses =
                (0..=SAMPLES).any(|at| inside(rect, along(&points, at as f32 / SAMPLES as f32)));
            if !crosses {
                continue;
            }
            let Some(sheet) = sheet_under(frame, control, rect, [start, end], context) else {
                continue;
            };
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a frame holds far fewer elements than u32::MAX"
            )]
            let (a, b, c) = (
                subject(frame, index as u32),
                subject(frame, control),
                subject(frame, sheet),
            );
            faults.push(fault(
                Rule::Overlap,
                context,
                format!(
                    "{} crosses {}, over {}, which covers both its ends",
                    a.describe(),
                    b.describe(),
                    c.describe()
                ),
                vec![a, b, c],
            ));
        }
    }
    faults
}

/// A panel of the flat layer painted under `control` that covers `control` and both `ends`, such
/// as a prompt's shade, if there is one.
fn sheet_under(
    frame: &Frame,
    control: u32,
    control_rect: Rect,
    ends: [Vec2; 2],
    context: &Context,
) -> Option<u32> {
    let center = Vec2::new(
        control_rect.x + control_rect.width * 0.5,
        control_rect.y + control_rect.height * 0.5,
    );
    (0..frame.resolved.len()).find_map(|index| {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a frame holds far fewer elements than u32::MAX"
        )]
        let index = index as u32;
        let element = &frame.resolved[index as usize];
        let sheet = index != control
            && element.place == Place::Layer
            && element.state.has(StateBits::PAINTED)
            && element.opacity > context.audit.transparent
            && within(element, center)
            && ends.iter().all(|&end| within(element, end))
            && frame.compare_paint(index, control) == Ordering::Less;
        sheet.then_some(index)
    })
}

/// Whether `point` lies inside `rect`.
fn inside(rect: Rect, point: Vec2) -> bool {
    point.x > rect.x
        && point.x < rect.x + rect.width
        && point.y > rect.y
        && point.y < rect.y + rect.height
}

/// The point `t` of the way along the cubic curve whose control points are `points`.
fn along(points: &[Vec2; 4], t: f32) -> Vec2 {
    let u = 1.0 - t;
    points[0] * (u * u * u)
        + points[1] * (3.0 * u * u * t)
        + points[2] * (3.0 * u * t * t)
        + points[3] * (t * t * t)
}
