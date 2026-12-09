//! The slow ambient light over the table in the Enhanced tier: soft light shafts and a few motes
//! drifting over the cloth, under the cards, for as long as the table shows.
//!
//! Arena's battlefield is a lit scene with slow motion in it. Light shafts slant in from one
//! corner (`IACoyoys7w8` at 1:07), and its scenes keep a dozen or so small motes alive at once,
//! each living 5 to 8 s and drifting at about a card width a second while it twinkles and
//! shrinks (`Scene_Battlefield_FDN`'s fireflies, `Scene_Battlefield_DSK`'s dust motes). Vellum
//! draws one default layer of both in its own warm table colors: the shafts as `Vfx::Ambient`
//! over the part of the table the window shows, and each mote as a small `Vfx::AmbientMote`
//! quad. The motes are not particles, so they take nothing from the frame's particle ceiling,
//! which the effects share.
//!
//! Both lie just over the cloth, below every card, so the depth test hides them under the cards.
//! They go in `Band::TableMarks` rather than `Band::Glows`, because a frame with anything in
//! `Band::Glows` runs the bloom passes, and this layer is in every frame.
//! Every position is a pure function of the clock, so the layer allocates nothing and a picture
//! at a given time is always the same. It is a state loop (`kit_fx::effects::vfx::write_state_loop`):
//! its `Material::Vfx` record wakes live hosts for each frame through `Frame::ambient_motion`,
//! while finite scripts and `--do still` still settle. The Baseline tier draws none of it, so
//! that a Baseline table at rest stays a still picture that needs no new frames.

use std::f32::consts::TAU;

use glam::{Affine3A, Quat, Vec2, Vec3};
use kit_base::atlas::Tier;
use kit_base::data::effect::Vfx;
use kit_base::data::light::AmbientTuning;
use kit_frame::frame::{Band, Draw, FrameBuilder};
use kit_fx::effects::vfx::{StateLoop, loop_time_s, unit_hash, write_state_loop};
use kit_space::camera::Camera;

/// The corners of the window in normalized device coordinates.
const CORNERS: [Vec2; 4] = [
    Vec2::new(-1.0, -1.0),
    Vec2::new(1.0, -1.0),
    Vec2::new(1.0, 1.0),
    Vec2::new(-1.0, 1.0),
];

/// Writes the ambient layer seen through `camera`, at `now` in nanoseconds, over a cloth lying
/// `depth` millimetres below the cards.
pub fn write(
    camera: &Camera,
    depth: f32,
    tuning: &AmbientTuning,
    now: u64,
    builder: &mut FrameBuilder,
) {
    if builder.tier() != Tier::Enhanced {
        return;
    }
    // The part of the table the window shows: the box round the points under its corners.
    let (low, high) = CORNERS.iter().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(low, high), &corner| {
            let at = camera.on_table(corner);
            (low.min(at), high.max(at))
        },
    );
    let size = (high - low).max(Vec2::ONE);
    let z = tuning.lift - depth;
    let centre = (low + high) / 2.0;
    let quad = Affine3A::from_scale_rotation_translation(
        size.extend(1.0),
        Quat::IDENTITY,
        centre.extend(z),
    );
    let shafts = StateLoop {
        kind: Vfx::Ambient,
        band: Band::TableMarks,
        seed: tuning.seed,
        now,
        aspect: size.y / size.x,
        tint: tuning.shaft_tint,
        opacity: 1.0,
        reduced_motion: builder.reduced_motion(),
    };
    write_state_loop(builder, quad, &shafts);
    // Under reduced motion the motes stand at their first moment instead of drifting.
    let time_s = if builder.reduced_motion() {
        0.0
    } else {
        loop_time_s(now)
    };
    write_motes(tuning, (low, size, z), time_s, builder);
}

/// Writes the motes over the box from `low` that is `size` large, at height `z`, `time_s`
/// seconds into the loop. Each mote is born at a random point, drifts in a random direction
/// while it sways across its path, twinkles, shrinks, and fades out; then the next one in its
/// place is born somewhere else.
fn write_motes(
    tuning: &AmbientTuning,
    (low, size, z): (Vec2, Vec2, f32),
    time_s: f32,
    builder: &mut FrameBuilder,
) {
    let card = builder.card().x;
    for index in 0..tuning.motes {
        let slot = index as usize;
        let life = tuning.life_s.x + tuning.life_s.y * unit_hash(slot, 0);
        let lives = time_s / life + unit_hash(slot, 1);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the loop's clock wraps at 1000 s, so a mote has lived fewer than 1000 lives"
        )]
        let generation = lives.floor() as u32;
        let age = lives.fract();
        let hash = |k: u32| unit_hash(slot, 8 + generation * 8 + k);
        let spread = 1.0 - 2.0 * tuning.margin;
        let born = low + size * (Vec2::splat(tuning.margin) + spread * Vec2::new(hash(0), hash(1)));
        let heading = Vec2::from_angle(TAU * hash(2));
        let speed = card * (tuning.speed.x + tuning.speed.y * hash(3));
        let sway = (age * TAU * tuning.sway.y + TAU * hash(4)).sin() * tuning.sway.x * card;
        let at = born + heading * speed * age * life + heading.perp() * sway;
        let fade = (age / tuning.fade.x).min(1.0) * ((1.0 - age) / tuning.fade.y).min(1.0);
        let wave = (age * TAU * tuning.twinkles + TAU * hash(5)).cos();
        let twinkle = 1.0 - tuning.twinkle_depth * (1.0 - wave) / 2.0;
        let grown = 1.0 - tuning.shrink * age;
        let width = card * (tuning.size.x + tuning.size.y * hash(6)) * grown;
        let [red, green, blue, alpha] = tuning.mote_tint;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a share of a byte, from 0 to 255"
        )]
        let alpha = (f32::from(alpha) * (fade * twinkle).clamp(0.0, 1.0)).round() as u8;
        let transform = Affine3A::from_scale_rotation_translation(
            Vec3::new(width, width, 1.0),
            Quat::IDENTITY,
            at.extend(z),
        );
        let tint = [red, green, blue, alpha];
        let mote = Draw::vfx(transform, tint, Vfx::AmbientMote, [age, 1.0, hash(7), 1.0]);
        if builder.reduced_motion() {
            builder.draw_frozen_vfx(Band::TableMarks, mote);
        } else {
            builder.draw(Band::TableMarks, mote);
        }
    }
}
