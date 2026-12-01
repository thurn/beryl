//! A round panel with evenly spaced choices.

use std::f32::consts::TAU;

use glam::Vec2;
use kit_base::tokens::{color, space};
use kit_frame::frame::Role;

use crate::element::{Element, Position};

/// Places choices clockwise from the top. The hub's diameter can differ from the choices'.
///
/// # Panics
///
/// Panics if there are more than 255 choices.
#[must_use]
pub fn choice_wheel(
    label: &str,
    diameter: f32,
    radius: f32,
    choices: impl ExactSizeIterator<Item = Element>,
    hub: (Element, f32),
) -> Element {
    let width = 2.0 * radius + diameter + 2.0 * space::S;
    let center = Vec2::splat(width / 2.0);
    let count = u8::try_from(choices.len()).expect("wheel choices fit in a byte");
    Element::new(Role::Region)
        .name(label)
        .width(width)
        .height(width)
        .background(color::SURFACE)
        .border((color::METAL, 1.0))
        .radius(width / 2.0)
        .children((0u8..).zip(choices).map(|(i, choice)| {
            let angle = TAU * f32::from(i) / f32::from(count);
            let point = center + radius * Vec2::new(angle.sin(), -angle.cos());
            round_at(choice, point, diameter)
        }))
        .child(round_at(hub.0, center, hub.1))
}

fn round_at(element: Element, center: Vec2, diameter: f32) -> Element {
    let offset = center - Vec2::splat(diameter / 2.0);
    element
        .position(Position::Absolute)
        .inset([Some(offset.y), None, None, Some(offset.x)])
        .width(diameter)
        .height(diameter)
        .radius(diameter / 2.0)
}
