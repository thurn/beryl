//! The Enhanced tier's ambient light over the table (`game_table::table::ambient`): the shafts
//! and the motes lie under the cards, drift with the clock, wake a live host, and cost the
//! Baseline tier nothing.

use game_table::profiles::Profile;
use game_table::table::{Camera, ambient};
use glam::{Affine3A, Mat3, Vec2, Vec3};
use kit_base::atlas::Tier;
use kit_base::data::effect::Vfx;
use kit_frame::frame::{Draw, Frame, FrameBuilder, Material};

const CORNERS: [Vec2; 4] = [
    Vec2::new(-1.0, -1.0),
    Vec2::new(1.0, -1.0),
    Vec2::new(1.0, 1.0),
    Vec2::new(-1.0, 1.0),
];

fn camera() -> Camera {
    let data = crate::test_data::data();
    let window = data.profiles.fallback().usual_window();
    let profile = Profile::for_window(&data.profiles, window);
    Camera::fit(profile.data().table.camera, window)
}

/// The frame the layer writes at `now` nanoseconds in `tier`.
fn frame(tier: Tier, now: u64) -> Frame {
    frame_with(tier, now, false)
}

/// The frame the layer writes at `now` nanoseconds in `tier`, with reduced motion on or off.
fn frame_with(tier: Tier, now: u64, reduced: bool) -> Frame {
    let data = crate::test_data::data();
    let mut frame = Frame::with_capacity(64, 8, 8);
    frame.set_reduced_motion(reduced);
    let mut builder = FrameBuilder::new(&mut frame, tier, data.card.size());
    ambient::write(&camera(), 0.5, &data.own.ambient, now, &mut builder);
    builder.finish();
    frame
}

fn of(frame: &Frame, material: Material) -> Vec<Draw> {
    (frame.draws.iter())
        .filter(|draw| draw.material == material as u8)
        .copied()
        .collect()
}

fn shafts(frame: &Frame) -> Draw {
    of(frame, Material::Vfx)[0]
}

fn motes(frame: &Frame) -> Vec<Draw> {
    (of(frame, Material::Vfx).into_iter())
        .filter(|draw| draw.uv[0] == Vfx::AmbientMote as u16)
        .collect()
}

fn transform(draw: &Draw) -> Affine3A {
    let m = draw.model;
    Affine3A::from_mat3_translation(
        Mat3::from_cols(
            Vec3::new(m[0], m[4], m[8]),
            Vec3::new(m[1], m[5], m[9]),
            Vec3::new(m[2], m[6], m[10]),
        ),
        Vec3::new(m[3], m[7], m[11]),
    )
}

#[test]
fn enhanced_draws_the_shafts_and_every_mote_under_the_cards_and_wakes_the_host() {
    let motes = crate::test_data::data().own.ambient.motes as usize;
    let frame = frame(Tier::Enhanced, 3_000_000_000);
    let kinds: Vec<u16> = of(&frame, Material::Vfx)
        .iter()
        .map(|draw| draw.uv[0])
        .collect();
    let mut expected = vec![Vfx::Ambient as u16];
    expected.extend(std::iter::repeat_n(Vfx::AmbientMote as u16, motes));
    assert_eq!(kinds, expected);
    assert_eq!(
        frame.load.particles, 0,
        "the motes leave the particle ceiling to the effects"
    );
    assert!(frame.ambient_motion);
    for draw in &frame.draws {
        let z = transform(draw).translation.z;
        assert!(z < 0.0, "the layer lies below the cards: {z}");
    }
}

#[test]
fn the_motes_drift_over_time_and_the_same_time_draws_the_same_picture() {
    let at = |now| motes(&frame(Tier::Enhanced, now));
    assert_eq!(at(3_000_000_000), at(3_000_000_000));
    let (before, after) = (at(3_000_000_000), at(3_500_000_000));
    let still = (before.iter().zip(&after))
        .filter(|(a, b)| transform(a).translation == transform(b).translation)
        .count();
    assert_eq!(still, 0, "every mote moves in half a second");
}

#[test]
fn baseline_draws_nothing_and_needs_no_frames() {
    let frame = frame(Tier::Baseline, 3_000_000_000);
    assert!(frame.draws.is_empty());
    assert!(!frame.ambient_motion);
}

#[test]
fn the_shafts_cover_the_whole_window() {
    let frame = frame(Tier::Enhanced, 0);
    let quad = transform(&shafts(&frame));
    let camera = camera();
    for corner in CORNERS {
        let at = camera.on_table(corner).extend(quad.translation.z);
        let local = quad.inverse().transform_point3(at);
        assert!(local.x.abs() <= 0.5 + 1e-4, "{corner} at {local}");
        assert!(local.y.abs() <= 0.5 + 1e-4, "{corner} at {local}");
    }
}

#[test]
fn the_shafts_hold_a_fixed_phase_under_reduced_motion() {
    let at = |now| frame_with(Tier::Enhanced, now, true);
    let (before, after) = (at(3_000_000_000), at(3_500_000_000));
    assert!(!before.ambient_motion, "no ambient ticks are requested");
    assert_eq!(
        shafts(&before).params.map(f32::to_bits),
        shafts(&after).params.map(f32::to_bits)
    );
    assert_eq!(motes(&before), motes(&after), "the motes hold still too");
}
