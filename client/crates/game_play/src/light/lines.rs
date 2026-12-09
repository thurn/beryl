//! Adapts a script arrow to the toolkit's screen-space curves.

use glam::Vec2;
use kit_base::data::light::Light;
use kit_fx::lines::{self, Shape};
use vellum_protocol::script::Arrow;

pub use kit_fx::lines::{End, along, cubic};

/// The quadratic curve for a script arrow between its two screen bounds.
#[must_use]
pub fn way_of(
    light: &Light,
    arrow: Arrow,
    from: End,
    to: End,
    sag: Option<f32>,
) -> Option<[Vec2; 3]> {
    let shape = match arrow {
        Arrow::Attack | Arrow::Block => Shape::Straight,
        Arrow::Source => Shape::Hanging,
        Arrow::FriendlyTarget | Arrow::HostileTarget => Shape::Arched,
    };
    lines::way_of(light, shape, from, to, sag)
}

/// Target and attack previews arch upward like Arena's aiming arrows
/// (`UrGalw_f35w 40:58`, `SswBO8aOOgc 33:32.2`). Block previews go directly to the pointer
/// (`IEXcjBn3BXk 22:20.8`).
pub(super) fn aim_way(light: &Light, arrow: Arrow, from: End, pointer: Vec2) -> Option<[Vec2; 3]> {
    let bow_scale = match arrow {
        Arrow::Block => None,
        Arrow::Attack => Some(0.65),
        _ => Some(1.25),
    };
    lines::aim_way(light, bow_scale, from, pointer)
}
