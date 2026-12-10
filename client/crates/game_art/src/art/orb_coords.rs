//! The life-orb coordinates shared by the HUD and the effects anchored to the life total.

use kit_frame::frame::ElementId;
use vellum_protocol::protocol::Side;

/// The screen node containing the life orb's core.
#[must_use]
pub const fn target_id(side: Side) -> ElementId {
    ElementId((1 << 23) + 16 + matches!(side, Side::OPPONENT) as u32)
}

/// The orb face's painted bounds, separate from the larger target box used by arrows.
#[must_use]
pub const fn face_id(side: Side) -> ElementId {
    ElementId(target_id(side).0 + 2)
}

/// The side whose life orb or face is registered with this id.
#[must_use]
pub fn target_side(id: ElementId) -> Option<Side> {
    [Side::YOU, Side::OPPONENT]
        .into_iter()
        .find(|&side| target_id(side) == id || face_id(side) == id)
}

/// The artwork's left, top, width and height, in units relative to its origin.
pub const ART: [f32; 4] = [-136.0, -57.0, 272.0, 116.0];

/// The center of the viewer's core, in artwork units below the origin.
pub const CORE_CY: f32 = -3.0;

/// The offset of the life total from the middle of the orb's artwork, in artwork units.
#[must_use]
pub fn face_offset(side: Side) -> f32 {
    let middle = ART[1] + ART[3] / 2.0;
    match side {
        Side::YOU => CORE_CY - middle,
        Side::OPPONENT => -CORE_CY - middle,
        _ => unreachable!("two seats"),
    }
}
