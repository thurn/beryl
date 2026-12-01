//! `fly` carries cards between resting poses, flipping them when their face changes.
//! The draw and zone-transfer splines are tuned in `data/client/verbs.json`.

use beryl_protocol::protocol::{Facing, Keyword, Side, Why, ZoneName};
use beryl_protocol::script::Act;
use glam::{Quat, Vec2, Vec3};
use std::f32::consts::PI;

use super::{StepIn, StepOut};
use game_table::table::Camera;
use kit_base::data::profiles::HeldDraw;
use kit_base::data::verbs::{
    ApexNode, ApexSpline3, Bowing, Fly, RelativeNode, StraightSpline, Turn,
};
use kit_base::pose::{
    Bow, HermiteCurve, MAX_SPLINE_INTERIOR, Pose, Segment, Shape, Spline, SplineNode,
};

mod mill;
mod separate;
mod window;

pub(crate) use separate::reseparate_retargeted;
use window::kept_in_window;
pub(crate) use window::start_at;

pub const BUILT: bool = true;

/// The path a flight takes.
enum Path {
    /// The straight line, rising `verbs.fly.arc` at its middle when `rises`.
    Straight {
        rises: bool,
    },
    /// Bowed toward one edge of the table: `toward` is 1 for the viewer's edge and -1 for the
    /// opponent's, as the web's `toward` is 1 down the stage.
    Bowed {
        bowing: Bowing,
        toward: f32,
        rises: bool,
    },
    DrawLocal,
    DrawOpponent,
    /// An arc toward the table center from the library to the graveyard.
    Mill,
    PlayLandLocal,
    PlayLandOpponent,
    CastLocal,
    CastOpponent,
    EnterFromStack {
        flying: bool,
    },
    LibraryToBattlefieldLocal,
    /// A card entering the battlefield from the opponent's library, or a known card returning from
    /// a graveyard to the opponent's hand: three-node showcase spline.
    FetchFar,
    ExileTransfer,
    /// A face-up card exiled from the opponent's hand: shown face up above their hand before
    /// moving small into their exile pile.
    ExileFromHandOpponent,
}

/// Draws and unknown cards put into hand by an effect share the draw path.
fn draws(act: &Act) -> bool {
    matches!(act, Act::Fly { from: ZoneName::Library, why, object, .. }
        if object.zone == ZoneName::Hand && (*why == Why::Draw || object.name.is_none()))
}

/// The path of the flight `act` makes, whose case is `case`.
fn path_of(act: &Act, case: Option<&str>, fly: &Fly) -> Path {
    let Act::Fly {
        from, object, why, ..
    } = act
    else {
        return Path::Straight { rises: true };
    };
    let mine = object.controller == Side::You;
    let toward = if mine { 1.0 } else { -1.0 };
    let draw_path = if mine {
        Path::DrawLocal
    } else {
        Path::DrawOpponent
    };
    match case {
        Some("draw" | "fast draw" | "draw of several") => return Path::DrawLocal,
        Some("opponent draw") => return draw_path,
        Some("mill") => return Path::Mill,
        Some("attachment joins host") => return Path::Straight { rises: true },
        _ if draws(act) => return draw_path,
        _ => {}
    }
    match (*from, object.zone) {
        (ZoneName::Hand, ZoneName::Stack) if mine => Path::CastLocal,
        (ZoneName::Hand, ZoneName::Stack) => Path::CastOpponent,
        (ZoneName::Exile, ZoneName::Stack | ZoneName::Battlefield) => Path::ExileTransfer,
        (_, ZoneName::Stack) => Path::Bowed {
            bowing: if mine { fly.bows.cast } else { fly.bows.theirs },
            toward,
            rises: true,
        },
        (ZoneName::Stack, ZoneName::Battlefield) => Path::EnterFromStack {
            flying: object.keywords.contains(&Keyword::Flying),
        },
        // The attachment slides with the permanent over the same interval, so the
        // permanent stays in the table plane during the control transfer.
        (ZoneName::Battlefield, ZoneName::Battlefield) => Path::Straight { rises: false },
        (ZoneName::Hand, ZoneName::Battlefield) if mine => Path::PlayLandLocal,
        (ZoneName::Hand, ZoneName::Battlefield) => Path::PlayLandOpponent,
        (ZoneName::Library, ZoneName::Battlefield) if object.owner == Side::You => {
            Path::LibraryToBattlefieldLocal
        }
        (ZoneName::Library, ZoneName::Battlefield) => Path::FetchFar,
        (ZoneName::Graveyard, ZoneName::Hand) if !mine && object.name.is_some() => Path::FetchFar,
        (ZoneName::Hand, ZoneName::Exile)
            if !mine && object.name.is_some() && object.facing == Facing::Up =>
        {
            Path::ExileFromHandOpponent
        }
        // The opponent's hand lies at the top of the frame. A discard drops from the
        // hand to the graveyard, so it should not rise farther above the table first.
        (ZoneName::Hand, ZoneName::Graveyard)
            if (matches!(case, Some("opponent discard" | "opponent random discard")) || !mine)
                && matches!(why, Why::Discard | Why::RandomDiscard) =>
        {
            Path::Straight { rises: false }
        }
        _ => Path::Straight { rises: true },
    }
}

/// Offsets the flight perpendicular to its projected path in the camera plane at the midpoint.
/// Screen projection accounts for flights whose endpoints are at different depths.
fn bow(bowing: &Bowing, toward: f32, (from, to): (Pose, Pose), camera: &Camera) -> Bow {
    let [right, up, back] = camera.axes();
    let Vec2 { x: across, y: rise } = screen_way(from.position, to.position, camera);
    // Of the two sides of the line, the one toward that edge of the table.
    let side = if across * toward < 0.0 { -1.0 } else { 1.0 };
    let off = side * bowing.share;
    Bow {
        offset: right * (rise * off - across * bowing.back) - up * (across * off),
        sharpness: 0.5_f32.ln() / bowing.peak.ln(),
        lean: (side * bowing.lean).to_radians(),
        axis: back,
    }
}

/// The way from `from` to `to` as `camera` shows it: how far `to` lies to the right of and
/// above `from` on the window, in millimetres at the depth of the way's middle (`bow`).
fn screen_way(from: Vec3, to: Vec3, camera: &Camera) -> Vec2 {
    let [right, ..] = camera.axes();
    let middle = from.midpoint(to);
    let points = camera.to_screen(middle + right).x - camera.to_screen(middle).x;
    let way = (camera.to_screen(to) - camera.to_screen(from)) / points;
    Vec2::new(way.x, -way.y)
}

/// The reading pose, sized by the hand or by the card's projected height at rest and
/// clamped to the safe area.
fn held_place(step: &StepIn<'_>, rest: Pose) -> Pose {
    let held = &step.verbs.fly.held;
    let camera = step.places.camera();
    let layout = step.places.layout();
    let size = camera.window.size;
    let (mut ndc, height) = match layout.play.held_draw {
        HeldDraw::Fixed { ndc, size } => (ndc, layout.hand.height * size),
        HeldDraw::OverRest { size: scale, foot } => {
            let (corners, _) = camera.card_box(&rest);
            let low = corners
                .iter()
                .copied()
                .reduce(Vec2::min)
                .unwrap_or_default();
            let high = corners
                .iter()
                .copied()
                .reduce(Vec2::max)
                .unwrap_or_default();
            let tall = (high.y - low.y) * scale;
            let middle = Vec2::new(
                f32::midpoint(low.x, high.x),
                low.y + (high.y - low.y) * foot - tall / 2.0,
            );
            (
                Vec2::new(
                    middle.x / (size.width / 2.0) - 1.0,
                    1.0 - middle.y / (size.height / 2.0),
                ),
                tall / size.height,
            )
        }
    };
    let place = |ndc: Vec2| camera.screen_pose(ndc, held.depth, Quat::IDENTITY, height);
    let mut pose = place(ndc);
    // The card faces the camera at a fixed depth, so it moves on the window as its `ndc` does,
    // one window's half width or height for each unit.
    let (corners, _) = camera.card_box(&pose);
    let inside = into_safe_area(&corners, camera);
    if inside != Vec2::ZERO {
        ndc += Vec2::new(
            inside.x / (size.width / 2.0),
            -inside.y / (size.height / 2.0),
        );
        pose = place(ndc);
    }
    Pose {
        turn: rest.turn,
        opacity: rest.opacity,
        ..pose
    }
}

/// The translation in screen points that fits the corners into the safe area as far as possible.
fn into_safe_area(corners: &[Vec2], camera: &Camera) -> Vec2 {
    let (size, inset) = (camera.window.size, camera.window.safe_area);
    let low = corners
        .iter()
        .copied()
        .reduce(Vec2::min)
        .unwrap_or_default();
    let high = corners
        .iter()
        .copied()
        .reduce(Vec2::max)
        .unwrap_or_default();
    let inward = |low: f32, high: f32, start: f32, end: f32| {
        if high > end {
            (end - high).max(start - low)
        } else if low < start {
            start - low
        } else {
            0.0
        }
    };
    Vec2::new(
        inward(low.x, high.x, inset.left, size.width - inset.right),
        inward(low.y, high.y, inset.top, size.height - inset.bottom),
    )
}

/// Whether a card's face changes on its way from `from` to `to`.
fn turns(from: Pose, to: Pose) -> bool {
    (from.turn - to.turn).abs() > 1e-4
}

/// Separate flip timing for draws and casts whose spline does not specify flip orientations.
fn turning_of(step: &StepIn<'_>, (from, to): (Pose, Pose)) -> Option<Turn> {
    let fly = &step.verbs.fly;
    turns(from, to).then_some(match step.timing.case.as_deref() {
        Some("mill") => fly.mill.turn,
        _ if draws(step.act) => fly.turn.draw,
        _ => fly.turn.cast,
    })
}

/// Moves `pose` in screen space at its current depth if any of its corners fall outside the
/// window's safe area.
fn clamped_to_safe_area(mut pose: Pose, camera: &Camera) -> Pose {
    let (corners, _) = camera.card_box(&pose);
    let inside = into_safe_area(&corners, camera);
    if inside != Vec2::ZERO {
        camera.move_in_screen(&mut pose, inside);
    }
    pose
}

/// Reference NDC endpoints of the local draw spline (library to hold spot) used to remap
/// interior waypoints proportionally on compact layouts where the hold spot sits above the hand.
const LOCAL_REF_FROM_NDC: Vec2 = Vec2::new(-0.74870, -0.81511);

/// Projects the viewer's six draw waypoints into the safe area. On compact layouts,
/// `hold_offset` spreads staggered draws in screen space.
fn local_draw_spline(step: &StepIn<'_>, (from, to): (Pose, Pose), hold_offset: Vec2) -> Shape {
    let spec = &step.verbs.fly.draw.local;
    let camera = step.places.camera();
    let camera_back = camera.axes()[2];
    let from_depth = camera.depth(from.position);
    let to_depth = camera.depth(to.position);
    let from_seen = from.scale / from_depth;
    let to_seen = to.scale / to_depth;
    let flips = turns(from, to);
    let stays_face_down = !flips && from.turn > 0.5;

    let (over_rest_ndc, hold_seen) = match step.places.layout().play.held_draw {
        HeldDraw::Fixed { size, .. } => (None, to_seen * size),
        HeldDraw::OverRest { .. } => {
            let hold = held_place(step, to);
            let mut ndc = camera.project(hold.position).truncate();
            if hold_offset != Vec2::ZERO {
                let size = camera.window.size;
                ndc += Vec2::new(
                    hold_offset.x / (size.width / 2.0),
                    -hold_offset.y / (size.height / 2.0),
                );
            }
            (Some(ndc), hold.scale / camera.depth(hold.position))
        }
    };
    let from_ndc = camera.project(from.position).truncate();
    let ref_hold_ndc = spec.nodes[3].ndc;
    let ref_span = ref_hold_ndc - LOCAL_REF_FROM_NDC;
    // With a shared library level with the hold, interpolate the endpoints' offsets so the
    // arc still rises off the library and comes down to the hold.
    let shifted = step.table.shared.is_some().then(|| {
        let hold_ndc = over_rest_ndc.unwrap_or(ref_hold_ndc);
        move |node: Vec2| {
            let near_hold = ((node.x - LOCAL_REF_FROM_NDC.x) / ref_span.x).clamp(0.0, 1.0);
            node + (from_ndc - LOCAL_REF_FROM_NDC) * (1.0 - near_hold)
                + (hold_ndc - ref_hold_ndc) * near_hold
        }
    });

    let mut interior = [SplineNode::default(); MAX_SPLINE_INTERIOR];
    for (index, node) in spec.nodes.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "index is 0..4")]
        let u = (index + 1) as f32 / 5.0;
        let ndc = match over_rest_ndc {
            _ if let Some(shift) = shifted => shift(node.ndc),
            Some(hold_ndc) if index == 3 => hold_ndc,
            Some(hold_ndc) => {
                // Keep the arc balanced between the endpoints in compact layouts.
                let share = (node.ndc - LOCAL_REF_FROM_NDC) / ref_span;
                from_ndc + (hold_ndc - from_ndc) * share
            }
            None => node.ndc,
        };
        let depth = (from_depth + (to_depth - from_depth) * node.depth_share).min(node.max_depth);
        let linear_seen = from_seen + (to_seen - from_seen) * u;
        let linear_rel = spec.from_rel_scale + (1.0 - spec.from_rel_scale) * u;
        let seen_scale = if index == 3 {
            hold_seen
        } else {
            linear_seen * (node.rel_scale / linear_rel)
        };
        let base = camera.screen_pose(ndc, depth, node.rotation, 0.1);
        let rotation = if flips {
            base.rotation
        } else if stays_face_down {
            from.rotation.slerp(to.rotation, u)
        } else if index == 0 {
            // Keep an already face-up card face up through the first waypoint.
            let node2 = camera
                .screen_pose(spec.nodes[1].ndc, depth, spec.nodes[1].rotation, 0.1)
                .rotation;
            from.rotation.slerp(node2, 0.5)
        } else {
            base.rotation
        };
        let probe = Pose {
            position: base.position,
            rotation,
            scale: seen_scale * depth,
            turn: if flips { 0.0 } else { from.turn },
            ..Pose::default()
        };
        let clamped = clamped_to_safe_area(probe, camera);
        interior[index] = SplineNode {
            position: clamped.position,
            rotation,
            seen_scale,
            weight: 1.0 / node.rel_scale,
        };
    }

    Shape::Spline(Spline::new(
        &interior,
        1.0 / spec.from_rel_scale,
        &to,
        spec.curve(),
        (flips, false),
        (camera.eye, camera_back),
    ))
}

/// Builds the opponent's four-node draw: a brief pause, a drop, then a sweep toward the hand.
fn opponent_draw_spline(step: &StepIn<'_>, (from, to): (Pose, Pose)) -> Shape {
    let spec = &step.verbs.fly.draw.opponent;
    let camera = step.places.camera();
    let camera_back = camera.axes()[2];
    let from_depth = camera.depth(from.position);
    let to_depth = camera.depth(to.position);
    let from_seen = from.scale / from_depth;
    let to_seen = to.scale / to_depth;

    let from_ndc = camera.project(from.position).truncate();
    let to_ndc = camera.project(to.position).truncate();
    // On compact layouts where the opponent's library sits on the left and their hand on the
    // right, mirror the horizontal waypoints so the card drops cleanly down the library side.
    let mirror_x = if from_ndc.x < to_ndc.x - 0.05 {
        -1.0
    } else {
        1.0
    };
    // Match the opponent hand's inverted fan at departure so the card pitches without spinning.
    let start_half_turn = (from.rotation * Vec3::Y).dot(to.rotation * Vec3::Y) < 0.0;
    let start_rot = if start_half_turn {
        from.rotation * Quat::from_rotation_z(PI)
    } else {
        from.rotation
    };

    let mut interior = [SplineNode::default(); 2];
    for (index, node) in spec.nodes.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "index is 0..2")]
        let u = (index + 1) as f32 / 3.0;
        let ndc = Vec2::new(node.ndc.x * mirror_x, node.ndc.y);
        let depth = from_depth + (to_depth - from_depth) * node.depth_share;
        let linear_seen = from_seen + (to_seen - from_seen) * u;
        let linear_rel = spec.from_rel_scale + (1.0 - spec.from_rel_scale) * u;
        let seen_scale = linear_seen * (node.rel_scale / linear_rel);
        let rotation = start_rot.slerp(to.rotation, node.pitch_blend);
        let base = camera.screen_pose(ndc, depth, Quat::IDENTITY, 0.1);
        let probe = Pose {
            position: base.position,
            rotation,
            scale: seen_scale * depth,
            turn: from.turn,
            ..Pose::default()
        };
        let clamped = clamped_to_safe_area(probe, camera);
        interior[index] = SplineNode {
            position: clamped.position,
            rotation,
            seen_scale,
            weight: 1.0 / node.rel_scale,
        };
    }

    Shape::Spline(Spline::new(
        &interior,
        1.0 / spec.from_rel_scale,
        &to,
        spec.curve(),
        (false, start_half_turn),
        (camera.eye, camera_back),
    ))
}

/// Builds the straight spline using the authored curve and endpoint depth ratio.
fn straight_spline(step: &StepIn<'_>, to: Pose, spec: &StraightSpline) -> Shape {
    let camera = step.places.camera();
    let camera_back = camera.axes()[2];
    Shape::Spline(Spline::new(
        &[],
        1.0 / spec.from_rel_scale,
        &to,
        spec.curve(),
        (false, false),
        (camera.eye, camera_back),
    ))
}

/// Builds a three-node camera-space spline with one interior apex waypoint (used for resolving
/// permanents leaving the stack, opponent land plays, and opponent library-to-battlefield).
fn apex_spline(
    step: &StepIn<'_>,
    (from, to): (Pose, Pose),
    from_rel_scale: f32,
    node: &ApexNode,
    curve: HermiteCurve,
    remove_half_turn: bool,
) -> Shape {
    let camera = step.places.camera();
    let camera_back = camera.axes()[2];
    let from_depth = camera.depth(from.position);
    let to_depth = camera.depth(to.position);
    let from_seen = from.scale / from_depth;
    let to_seen = to.scale / to_depth;
    let flips = turns(from, to) && from.turn > 0.5 && to.turn < 0.5;
    let stays_face_down = !flips && from.turn > 0.5;
    let start_half_turn =
        remove_half_turn && flips && (from.rotation * Vec3::Y).dot(to.rotation * Vec3::Y) < 0.0;

    let depth = (from_depth + (to_depth - from_depth) * node.depth_share).min(node.max_depth);
    let linear_seen = f32::midpoint(from_seen, to_seen);
    let linear_rel = f32::midpoint(from_rel_scale, 1.0);
    let seen_scale = linear_seen * (node.rel_scale / linear_rel);
    let base = camera.screen_pose(node.ndc, depth, node.rotation, 0.1);
    let rotation = if stays_face_down {
        from.rotation.slerp(to.rotation, 0.5)
    } else {
        base.rotation
    };
    let probe = Pose {
        position: base.position,
        rotation,
        scale: seen_scale * depth,
        turn: if flips { 0.0 } else { from.turn },
        ..Pose::default()
    };
    let mut apex = clamped_to_safe_area(probe, camera);
    let build = |apex: Pose| {
        Spline::new(
            &[SplineNode {
                position: apex.position,
                rotation,
                seen_scale,
                weight: 1.0 / node.rel_scale,
            }],
            1.0 / from_rel_scale,
            &to,
            curve,
            (flips, start_half_turn),
            (camera.eye, camera_back),
        )
    };
    let mut spline = build(apex);
    let top = |pose: Pose| {
        let (corners, _) = camera.card_box(&pose);
        corners
            .iter()
            .map(|corner| corner.y)
            .fold(f32::INFINITY, f32::min)
    };
    let edge = camera.window.safe_area.top;
    let apex_top = top(apex);
    let top_room = apex_top - edge;
    let half_height = camera.to_screen(apex.position).y - apex_top;
    // A card turning between waypoints can project higher than the apex. Lower the waypoint
    // while keeping both endpoints fixed.
    if top_room <= half_height && top(from) >= edge && top(to) >= edge {
        for _ in 0..3 {
            let highest = (1..LOOKS)
                .map(|sample| spline.pose_at(&from, &to, f32::from(sample) / f32::from(LOOKS)))
                .map(top)
                .fold(f32::INFINITY, f32::min);
            if highest >= edge {
                break;
            }
            // Away from the apex the path receives only part of the correction.
            camera.move_in_screen(&mut apex, Vec2::new(0.0, 2.0 * (edge - highest) + 0.5));
            spline = build(apex);
        }
    }
    Shape::Spline(spline)
}

/// Builds an endpoint-relative spline with one or two interior waypoints placed proportionally
/// between `from` and `to` in NDC (used for local and opponent spells cast from hand to stack).
fn relative_spline(
    step: &StepIn<'_>,
    (from, to): (Pose, Pose),
    from_rel_scale: f32,
    nodes: &[RelativeNode],
    curve: HermiteCurve,
    flip_back: bool,
) -> Shape {
    let camera = step.places.camera();
    let camera_back = camera.axes()[2];
    let from_depth = camera.depth(from.position);
    let to_depth = camera.depth(to.position);
    let from_seen = from.scale / from_depth;
    let to_seen = to.scale / to_depth;
    let from_ndc = camera.project(from.position).truncate();
    let to_ndc = camera.project(to.position).truncate();
    let span_ndc = to_ndc - from_ndc;
    let flips = flip_back && turns(from, to) && from.turn > 0.5 && to.turn < 0.5;
    let stays_face_down = !flips && from.turn > 0.5;
    // Remove the 180-degree local-Z inversion on opponent hand cards so face-down cast flips
    // pitch cleanly top-over-bottom without spinning in-plane.
    let start_half_turn = flips && (from.rotation * Vec3::Y).dot(to.rotation * Vec3::Y) < 0.0;

    let count = nodes.len().min(MAX_SPLINE_INTERIOR);
    let mut interior = [SplineNode::default(); MAX_SPLINE_INTERIOR];
    #[expect(clippy::cast_precision_loss, reason = "count is 1..=2")]
    let spans = (count + 1) as f32;
    for (index, node) in nodes.iter().take(count).enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "index is 0..2")]
        let u = (index + 1) as f32 / spans;
        let ndc = from_ndc + span_ndc * node.ndc_share;
        let depth = from_depth + (to_depth - from_depth) * node.depth_share;
        let linear_seen = from_seen + (to_seen - from_seen) * u;
        let linear_rel = from_rel_scale + (1.0 - from_rel_scale) * u;
        let seen_scale = linear_seen * (node.rel_scale / linear_rel);
        let base = camera.screen_pose(ndc, depth, node.rotation, 0.1);
        let rotation = if flips || (!flip_back && !stays_face_down) {
            base.rotation
        } else {
            from.rotation.slerp(to.rotation, u)
        };
        let probe = Pose {
            position: base.position,
            rotation,
            scale: seen_scale * depth,
            turn: if flips { 0.0 } else { from.turn },
            ..Pose::default()
        };
        let clamped = clamped_to_safe_area(probe, camera);
        interior[index] = SplineNode {
            position: clamped.position,
            rotation,
            seen_scale,
            weight: 1.0 / node.rel_scale,
        };
    }

    Shape::Spline(Spline::new(
        &interior[..count],
        1.0 / from_rel_scale,
        &to,
        curve,
        (flips, start_half_turn),
        (camera.eye, camera_back),
    ))
}

pub fn play(step: &StepIn<'_>, out: &mut StepOut<'_>) {
    super::showcase::put_away(step, out);
    let fly = &step.verbs.fly;
    let (Some(subject), Some(from), Some(to)) = (step.subject, step.from, step.to) else {
        return;
    };
    let between = Segment::between(from, to, step.own, step.curve);
    // A card that stays at the end of a row stays out of view.
    let travels = from.position.truncate() != to.position.truncate();
    let arc = |rises: bool| {
        if rises && travels { fly.arc } else { 0.0 }
    };
    let path = path_of(step.act, step.timing.case.as_deref(), fly);
    let paths = &fly.paths;
    let straight = |spec| separate::straight_spline(step, subject, between, spec);
    let apex = |s, n: &ApexNode, c, h| Some(apex_spline(step, (from, to), s, n, c, h));
    let apex3 = |p: &ApexSpline3| apex(p.from_rel_scale, &p.node, p.curve(), false);
    let rel = |s, n: &[RelativeNode], c, f| Some(relative_spline(step, (from, to), s, n, c, f));
    let spline = match path {
        Path::DrawLocal => Some(separate::local_draw(step, subject, between, |offset| {
            local_draw_spline(step, (from, to), offset)
        })),
        Path::DrawOpponent => Some(opponent_draw_spline(step, (from, to))),
        Path::Mill => Some(mill::path(step, from, to)),
        Path::PlayLandLocal => Some(straight(&paths.place_near)),
        Path::PlayLandOpponent => {
            let p = &paths.place_far;
            apex(p.from_rel_scale, &p.node, p.curve(), false)
        }
        Path::CastLocal => {
            let p = &paths.send_near;
            rel(p.from_rel_scale, &[p.node], p.curve(), false)
        }
        Path::CastOpponent => {
            let p = &paths.send_far;
            rel(p.from_rel_scale, &p.nodes, p.curve(), true)
        }
        Path::EnterFromStack { flying: true } => apex3(&paths.settle_gliding),
        Path::EnterFromStack { flying: false } => apex3(&paths.settle_default),
        Path::LibraryToBattlefieldLocal => Some(straight(&paths.fetch_near)),
        Path::FetchFar => apex3(&paths.fetch_far),
        Path::ExileTransfer => Some(straight(&paths.return_drift)),
        Path::ExileFromHandOpponent => {
            let p = &paths.show_far;
            let mut node = p.node;
            node.ndc.x = step.places.camera().project(from.position).x;
            apex(p.from_rel_scale, &node, p.curve(), true)
        }
        Path::Straight { .. } | Path::Bowed { .. } => None,
    };
    let turning = turning_of(step, (from, to));
    if let Some(shape) = spline {
        let flips = matches!(&shape, Shape::Spline(spline) if spline.flips());
        let mut segment = Segment { shape, ..between };
        segment.turning = turning.filter(|_| !flips);
        out.segment(subject, segment);
        return;
    }
    let segment = match path {
        Path::Straight { rises } => Segment {
            arc: arc(rises),
            ..between
        },
        Path::Bowed {
            bowing,
            toward,
            rises,
        } => Segment {
            arc: arc(rises),
            shape: Shape::Bowed(bow(&bowing, toward, (from, to), step.places.camera())),
            ..between
        },
        _ => between,
    };
    let segment = kept_in_window(
        Segment { turning, ..segment },
        step.places.camera(),
        step.places.layout().target,
    );
    let segment = separate::bowed(step, subject, segment);
    out.segment(subject, segment);
}

/// The subdivisions of a flight when checking whether it fits in the window.
const LOOKS: u16 = 24;
