//! The smoke and dust drawn when a permanent enters the battlefield end inside their quads, so
//! no straight side of a quad shows on the table. The player saw a faint rectangle round each
//! creature that entered: the landing dust's dark ground shadow was still at about half strength
//! where `vfx_quad_edge` began to fade it, and that fade follows the quad's straight sides.
//!
//! A rendered check, because only the pixels show it: the effect is drawn over a grey table
//! (on a black one the shadow cannot be seen), and the part of the quad outside the oval
//! inscribed in it, its corners and the rim along its sides, must show the table unchanged.

use glam::{Affine3A, Quat, Vec2, Vec3};
use kit_base::atlas::Tier;
use kit_frame::frame::{Band, Draw, Vfx};

use super::enhanced::enhanced;
use super::render::{Picture, draw_in, overhead, rectangle};

/// A mid-grey table, so that both the shadow's darkening and the dust's glow show.
const TABLE: [u8; 3] = [90, 90, 90];
/// The quad's width in millimetres; the camera shows one millimetre per pixel.
const WIDTH: f32 = 100.0;
/// The quad's height over its width, as `data/client/effects/settle.json` draws it.
const ASPECT: f32 = 1.35;
/// How far a pixel outside the oval may be from the table's color, in levels of 255.
const TOLERANCE: u8 = 2;

fn shade(renderer: &mut beryl_render::Renderer, kind: Vfx, style: u8, t: f32) -> Picture {
    let transform = Affine3A::from_scale_rotation_translation(
        Vec3::new(WIDTH, WIDTH * ASPECT, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let tint = [255, 198, 127, 255];
    let draw = Draw::vfx_styled(transform, tint, kind, style, [t, 1.0, 0.3, ASPECT]);
    let table = rectangle(Vec2::ZERO, Vec2::splat(400.0), 0.0, TABLE);
    let records = [(Band::Opaque, table), (Band::Glows, draw)];
    draw_in(Tier::Enhanced, renderer, overhead(), (200, 200), &records).0
}

/// The largest change to the table's color at a point inside the quad but outside the oval
/// inscribed in it, with a margin of `margin` of the oval's radius.
fn outside_oval(picture: &Picture, margin: f32) -> u8 {
    let (half_x, half_y) = (WIDTH * 0.5, WIDTH * ASPECT * 0.5);
    let mut worst = 0;
    for step_y in -50..=50 {
        for step_x in -50..=50 {
            let (u, v) = (step_x as f32 / 50.0, step_y as f32 / 50.0);
            if u.hypot(v) < 1.0 + margin {
                continue;
            }
            let pixel = picture.overhead(u * half_x * 0.99, v * half_y * 0.99);
            let change = pixel.iter().zip(TABLE).map(|(&a, b)| a.abs_diff(b));
            worst = worst.max(change.max().unwrap_or(0));
        }
    }
    worst
}

#[test]
fn entry_smoke_and_dust_end_inside_an_oval_in_their_quads() {
    let mut renderer = enhanced();
    // Every landing dust style (three sizes, on the ground and flying) and the mythic glow.
    let effects = (0..6).map(|style| (Vfx::Settle, style));
    for (kind, style) in effects.chain([(Vfx::MythicArrival, 0)]) {
        for step in 0..20 {
            let t = (step as f32 + 0.5) / 20.0;
            let picture = shade(&mut renderer, kind, style, t);
            let change = outside_oval(&picture, 0.03);
            assert!(
                change <= TOLERANCE,
                "{kind:?} style {style} at {t:.3} changes the table by {change} levels \
                 outside the oval in its quad, so the quad's sides show"
            );
        }
    }
}
