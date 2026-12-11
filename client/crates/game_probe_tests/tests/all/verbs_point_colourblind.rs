//! Tests for Baseline dashed opposing target arrows and double-chevron heads in colourblind mode.

use game_play::light::arrows::RIBBON;
use glam::{Vec2, Vec3};
use kit_base::palette::Palette;
use kit_frame::frame::{Draw, Frame, Material, Role};
use vellum_protocol::script::{Arrow, Span};

use crate::verbs_point::{Played, card, point, point_timing, pointed, regular_context};

fn glow_body_draws(frame: &Frame, tone: [u8; 4]) -> Vec<&Draw> {
    frame
        .draws
        .iter()
        .filter(|draw| {
            draw.material == Material::Glow as u8 && draw.tint[..3] == tone[..3] && draw.tint[3] > 0
        })
        .collect()
}

fn arrow_corners(frame: &Frame) -> [Vec2; 4] {
    frame
        .resolved
        .iter()
        .find(|element| element.role == Role::Arrow)
        .expect("expected one Role::Arrow element")
        .corners
}

fn assert_double_chevron_head(
    chevron_draws: &[&Draw],
    tip: Vec2,
    end_tangent: Vec2,
    project: &impl Fn([f32; 12], Vec3) -> Vec2,
) {
    let wing_ends = |draw: &Draw| {
        (
            project(draw.model, Vec3::X * -0.5),
            project(draw.model, Vec3::X * 0.5),
        )
    };
    for draw in &chevron_draws[2..] {
        let (p0, p1) = wing_ends(draw);
        let dir = (p1 - p0).normalize();
        assert!(
            dir.dot(end_tangent).abs() < 0.85,
            "front chevron wing must angle away from the shaft"
        );
        let near = if p0.distance(tip) < p1.distance(tip) {
            p0
        } else {
            p1
        };
        assert!(
            near.distance(tip) < 0.5,
            "front chevron wings must meet at the arrow tip {tip}, got {near}"
        );
    }
    let (r0a, r0b) = wing_ends(chevron_draws[0]);
    let (r1a, r1b) = wing_ends(chevron_draws[1]);
    let rear_meet = [r0a, r0b]
        .into_iter()
        .flat_map(|a| [r1a, r1b].into_iter().map(move |b| (a, b)))
        .min_by(|x, y| x.0.distance(x.1).total_cmp(&y.0.distance(y.1)))
        .unwrap();
    assert!(
        rear_meet.0.distance(rear_meet.1) < 0.5,
        "rear chevron wings must meet at a shared tip"
    );
    assert!(
        rear_meet.0.distance(tip) > 5.0,
        "rear chevron tip must sit behind the front chevron tip"
    );
}

fn assert_dashed_shaft(shaft_draws: &[&Draw], project: &impl Fn([f32; 12], Vec3) -> Vec2) {
    let ends: Vec<(Vec2, Vec2)> = shaft_draws
        .iter()
        .map(|draw| {
            (
                project(draw.model, Vec3::X * -0.5),
                project(draw.model, Vec3::X * 0.5),
            )
        })
        .collect();
    let gaps = ends
        .windows(2)
        .filter(|pair| {
            [
                pair[0].0.distance(pair[1].0),
                pair[0].0.distance(pair[1].1),
                pair[0].1.distance(pair[1].0),
                pair[0].1.distance(pair[1].1),
            ]
            .into_iter()
            .fold(f32::INFINITY, f32::min)
                > 2.0
        })
        .count();
    assert!(
        gaps >= 2,
        "dashed hostile arrow must have gaps between dashes, found {gaps}"
    );
}

/// With Colourblind indicators on in Baseline, a friendly target arrow stays a solid `RIBBON`-piece
/// strip with identical geometry to default mode, while a hostile target arrow is broken into
/// separate dashes with gaps along its shaft and ends in a four-wing double-chevron head. The
/// `arrow_overlap` interface check still sees the dashed arrow's `Role::Arrow` curve and passes.
#[test]
fn colourblind_hostile_arrow_is_dashed_with_double_chevron() {
    let (mut played, start, cards) = Played::new();
    let from = card(cards.angel);
    let to = card(cards.island);

    let friendly_begin = point(Span::Begin, Arrow::FriendlyTarget, from, to);
    let friendly_end = point(Span::End, Arrow::FriendlyTarget, from, to);
    let begun = played.play(
        pointed(&start, vec![(friendly_begin, point_timing("target arrow"))]),
        |_, _| {},
    );
    let friendly_off = played.last_frame();
    let off_models: Vec<[f32; 12]> =
        glow_body_draws(&friendly_off, Palette::DEFAULT.friendly_target)
            .iter()
            .map(|draw| draw.model)
            .collect();
    assert_eq!(off_models.len(), RIBBON);

    played.drawn.set_colourblind(true);
    let friendly_on = played.last_frame();
    let on_models: Vec<[f32; 12]> =
        glow_body_draws(&friendly_on, Palette::COLOURBLIND.friendly_target)
            .iter()
            .map(|draw| draw.model)
            .collect();
    assert_eq!(
        on_models, off_models,
        "friendly target arrow keeps the exact same solid geometry in colourblind mode"
    );

    played.drawn.set_colourblind(false);
    let cleared = played.play(
        pointed(&begun, vec![(friendly_end, point_timing("end"))]),
        |_, _| {},
    );

    let hostile_begin = point(Span::Begin, Arrow::HostileTarget, from, to);
    played.play(
        pointed(
            &cleared,
            vec![(hostile_begin, point_timing("target arrow"))],
        ),
        |_, _| {},
    );
    let hostile_off = played.last_frame();
    assert_eq!(
        glow_body_draws(&hostile_off, Palette::DEFAULT.hostile_target).len(),
        RIBBON
    );
    let off_arrow = arrow_corners(&hostile_off);

    played.drawn.set_colourblind(true);
    let hostile_on = played.last_frame();
    let hostile_on_body = glow_body_draws(&hostile_on, Palette::COLOURBLIND.hostile_target);
    let on_arrow = arrow_corners(&hostile_on);
    assert_eq!(
        on_arrow, off_arrow,
        "dashed arrow keeps the same Role::Arrow curve for overlap checks"
    );

    let camera = played.show.table().camera();
    let project = |model: [f32; 12], local: Vec3| {
        let column = |index: usize| Vec3::new(model[index], model[index + 4], model[index + 8]);
        camera
            .to_screen(column(3) + column(0) * local.x + column(1) * local.y + column(2) * local.z)
    };
    assert!(
        hostile_on_body.len() >= 6,
        "dashed shaft plus four double-chevron wings, found {}",
        hostile_on_body.len()
    );
    let (shaft_draws, chevron_draws) = hostile_on_body.split_at(hostile_on_body.len() - 4);
    assert_double_chevron_head(
        chevron_draws,
        on_arrow[3],
        (on_arrow[3] - on_arrow[2]).normalize(),
        &project,
    );
    assert_dashed_shaft(shaft_draws, &project);

    let context = regular_context();
    let faults = kit_probe::agent::arrow_overlap::arrow_overlap(&hostile_on, &context);
    assert!(
        faults.is_empty(),
        "dashed arrow must pass arrow_overlap: {faults:?}"
    );
}
