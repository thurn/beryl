//! Procedural Enhanced-tier combat VFX rendered offscreen: attacker chevrons (unblocked crimson
//! and blocked gold), blocker golden crescent shield, time-varying plasma, clean edge fade within
//! `kit_frame::frame::vfx` quad padding, and additive bloom spill.

use glam::{Affine3A, Quat, Vec2, Vec3};
use kit_base::atlas::Tier;
use kit_frame::frame::{Band, Draw, LineStyle, Vfx, vfx};

use super::enhanced::enhanced;
use super::render::{Picture, draw_in, overhead, rectangle};

fn black_table() -> Draw {
    rectangle(Vec2::ZERO, Vec2::splat(400.0), 0.0, [0, 0, 0])
}

fn placed_vfx(kind: Vfx, base_width: f32, height: f32, pad: [f32; 3], params: [f32; 4]) -> Draw {
    let (size, _) = vfx::padded_quad(base_width, height, pad);
    let transform = Affine3A::from_scale_rotation_translation(
        size.extend(1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    Draw::vfx(transform, [255; 4], kind, params)
}

fn render_vfx(renderer: &mut vellum_render::Renderer, draw: Draw) -> Picture {
    let records = [(Band::Opaque, black_table()), (Band::Glows, draw)];
    draw_in(Tier::Enhanced, renderer, overhead(), (200, 200), &records).0
}

fn channel_sums(picture: &Picture) -> [u64; 3] {
    let mut sums = [0_u64; 3];
    for pixel in picture.pixels.as_chunks::<4>().0 {
        sums[0] += u64::from(pixel[0]);
        sums[1] += u64::from(pixel[1]);
        sums[2] += u64::from(pixel[2]);
    }
    sums
}

#[test]
fn unblocked_and_blocked_chevrons_and_blocker_shield_render_distinct_palettes() {
    let mut renderer = enhanced();
    let aspect = 0.25;
    let unblocked = render_vfx(
        &mut renderer,
        placed_vfx(
            Vfx::Chevron,
            100.0,
            25.0,
            vfx::CHEVRON_PAD,
            [0.5, 1.0, 0.2, aspect],
        ),
    );
    let blocked = render_vfx(
        &mut renderer,
        placed_vfx(
            Vfx::ChevronBlocked,
            100.0,
            25.0,
            vfx::CHEVRON_PAD,
            [0.5, 1.0, 0.2, aspect],
        ),
    );
    let shield = render_vfx(
        &mut renderer,
        placed_vfx(
            Vfx::ShieldDome,
            100.0,
            22.0,
            vfx::SHIELD_PAD,
            [0.5, 1.0, 0.2, 0.22],
        ),
    );

    let [ur, ug, ub] = channel_sums(&unblocked);
    let [br, bg, bb] = channel_sums(&blocked);
    let [sr, sg, sb] = channel_sums(&shield);

    assert!(ur > 100_000, "unblocked chevron lights up strongly: {ur}");
    assert!(
        ur > ug * 2 && ug > ub,
        "unblocked is crimson-orange: {:?}",
        [ur, ug, ub]
    );

    assert!(br > 80_000, "blocked chevron lights up strongly: {br}");
    assert!(
        bg * ur > ug * br,
        "blocked chevron shifts warmer/gold than unblocked: blocked={:?}, unblocked={:?}",
        [br, bg, bb],
        [ur, ug, ub]
    );
    assert!(
        br > bg && bg > bb,
        "blocked chevron is golden: {:?}",
        [br, bg, bb]
    );

    assert!(sr > 80_000, "blocker shield lights up strongly: {sr}");
    assert!(
        sr > sg && sg > sb,
        "blocker shield is golden: {:?}",
        [sr, sg, sb]
    );
}

#[test]
fn combat_vfx_animates_over_time_and_respects_fade_and_quad_edges() {
    let mut renderer = enhanced();
    let t0 = render_vfx(
        &mut renderer,
        placed_vfx(
            Vfx::Chevron,
            100.0,
            25.0,
            vfx::CHEVRON_PAD,
            [0.0, 1.0, 0.3, 0.25],
        ),
    );
    let t1 = render_vfx(
        &mut renderer,
        placed_vfx(
            Vfx::Chevron,
            100.0,
            25.0,
            vfx::CHEVRON_PAD,
            [0.75, 1.0, 0.3, 0.25],
        ),
    );
    let diff = t0
        .pixels
        .iter()
        .zip(&t1.pixels)
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        diff > 500,
        "plasma changes visibly over time: {diff} channel diffs"
    );

    let faded = render_vfx(
        &mut renderer,
        placed_vfx(
            Vfx::ShieldDome,
            100.0,
            22.0,
            vfx::SHIELD_PAD,
            [0.5, 0.0, 0.3, 0.22],
        ),
    );
    assert_eq!(channel_sums(&faded), [0, 0, 0], "zero fade draws nothing");

    // Far corners of the 200x200 target stay dark, confirming no unclipped edge artifacts.
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(t0.at(x, y), [0, 0, 0], "corner ({x}, {y}) stays dark");
    }
}

fn render_layer_vfx(renderer: &mut vellum_render::Renderer, draw: Draw) -> Picture {
    let records = [(Band::Opaque, black_table()), (Band::LayerCover, draw)];
    draw_in(Tier::Enhanced, renderer, overhead(), (200, 200), &records).0
}

/// The interface audit sees the arrow's curve. Render it to check that the shader actually
/// leaves dark pixels between consecutive dashes and draws two pairs of luminous wings.
#[test]
fn opposing_enhanced_target_arrow_has_gaps_and_two_chevrons_with_colourblind_indicators() {
    let mut renderer = enhanced();
    let style = LineStyle::HostileTarget;
    let transform = |x, width, height| {
        Affine3A::from_scale_rotation_translation(
            Vec3::new(width, height, 1.0),
            Quat::IDENTITY,
            Vec3::new(x, 0.0, 1.0),
        )
    };
    let shaft = Draw::vfx_line_ribbon(
        transform(0.0, 160.0, 44.0),
        1.0,
        style,
        [1.0; 2],
        [0.0; 2],
        [0.5, 0.0, 1.0, 8.0],
    );
    let spearhead = Draw::vfx_line_head(
        transform(61.0, 59.0, 34.0),
        1.0,
        style,
        [0.5, 1.0, 0.2, vfx::LINE_HEAD_ASPECT],
    );
    let mut dashes = shaft.with_line_dashes(0.75, 0.15, 0.5);
    let mut chevrons =
        Draw::vfx_line_chevrons(transform(68.75, 37.5, 35.0), 1.0, style, [4.0, 4.0, 5.0]);
    dashes.uv[3] |= vfx::LINE_COLOURBLIND;
    chevrons.uv[3] |= vfx::LINE_COLOURBLIND;
    let mut arrow = |shaft, head| {
        let records = [
            (Band::Opaque, black_table()),
            (Band::LayerCover, shaft),
            (Band::LayerCover, head),
        ];
        draw_in(
            Tier::Enhanced,
            &mut renderer,
            overhead(),
            (200, 200),
            &records,
        )
        .0
    };
    let off = arrow(shaft, spearhead);
    let on = arrow(dashes, chevrons);
    for x in [-38.0, -14.0, 10.0, 34.0] {
        let gap = on.overhead(x, 0.0)[0];
        assert!(gap < 30, "gap at {x} should be dark, got {gap}");
        assert!(
            on.overhead(x - 12.0, 0.0)[0] > 140,
            "dash before {x} should be bright"
        );
        assert!(
            off.overhead(x, 0.0)[0] > 140,
            "default ribbon should stay solid at {x}"
        );
    }
    for x in [62.5, 75.0] {
        let centre = on.overhead(x, 0.0)[0];
        for y in [-5.0, 5.0] {
            let wing = on.overhead(x, y)[0];
            assert!(
                wing > 140 && wing.saturating_sub(centre) > 50,
                "wing at ({x}, {y}) should stand out from the centre: wing {wing}, centre {centre}"
            );
        }
    }
}

#[test]
fn enhanced_line_ribbons_and_spearheads_render_distinct_arena_palettes_in_layer_cover() {
    let mut renderer = enhanced();
    let ribbon_tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(140.0, 44.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let mut ribbon = |style: LineStyle, time_s: f32, opacity: f32| {
        render_layer_vfx(
            &mut renderer,
            Draw::vfx_line_ribbon(
                ribbon_tf,
                opacity,
                style,
                [1.0, 0.85],
                [0.0, 0.0],
                [time_s, 0.15, 0.85, 8.0],
            ),
        )
    };

    let aim = channel_sums(&ribbon(LineStyle::Aim, 0.5, 1.0));
    let friendly = channel_sums(&ribbon(LineStyle::FriendlyTarget, 0.5, 1.0));
    let attack = channel_sums(&ribbon(LineStyle::Attack, 0.5, 1.0));
    let block = channel_sums(&ribbon(LineStyle::Block, 0.5, 1.0));
    let source = channel_sums(&ribbon(LineStyle::Source, 0.5, 1.0));

    assert!(
        aim[2] > aim[0] * 2 && aim[1] > aim[0],
        "aim is cyan: {aim:?}"
    );
    assert!(
        friendly[1] > friendly[0] * 2 && friendly[1] > friendly[2],
        "friendly target is green: {friendly:?}"
    );
    assert!(
        attack[0] > attack[1] * 3 / 2 && attack[0] > attack[2] && attack[2] > attack[1],
        "attack beam is rose-crimson: {attack:?}"
    );
    assert!(
        block[0] > block[1] && block[1] > block[2] * 3 / 2,
        "block beam is solar gold: {block:?}"
    );
    assert!(
        source[1] > source[0] && source[1] < aim[1],
        "source line is delicate pale teal-silver: source={source:?}, aim={aim:?}"
    );

    // Scrolling wisps change over time, and zero opacity draws nothing.
    let t0 = ribbon(LineStyle::Aim, 0.0, 1.0);
    let t1 = ribbon(LineStyle::Aim, 0.75, 1.0);
    let diff = t0
        .pixels
        .iter()
        .zip(&t1.pixels)
        .filter(|(a, b)| a != b)
        .count();
    assert!(diff > 400, "line plasma animates over time: {diff}");
    assert_eq!(
        channel_sums(&ribbon(LineStyle::Aim, 0.5, 0.0)),
        [0, 0, 0],
        "zero opacity draws nothing"
    );

    // Faceted spearhead lights up in the matching palette and fades before quad corners.
    let head_tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(90.0, 50.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let head = render_layer_vfx(
        &mut renderer,
        Draw::vfx_line_head(
            head_tf,
            1.0,
            LineStyle::Aim,
            [0.5, 1.0, 0.2, vfx::LINE_HEAD_ASPECT],
        ),
    );
    let head_sums = channel_sums(&head);
    assert!(
        head_sums[2] > 50_000 && head_sums[2] > head_sums[0] * 2,
        "cyan spearhead renders strongly in layer cover: {head_sums:?}"
    );
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(
            head.at(x, y),
            [0, 0, 0],
            "head corner ({x}, {y}) stays dark"
        );
    }
}

#[test]
fn target_arrow_head_has_a_sunburst_that_combat_beams_lack() {
    let mut renderer = enhanced();
    let head_tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(90.0, 50.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let mut lit = |style: LineStyle, time_s: f32| {
        let picture = render_layer_vfx(
            &mut renderer,
            Draw::vfx_line_head(
                head_tf,
                1.0,
                style,
                [time_s, 1.0, 0.2, vfx::LINE_HEAD_ASPECT],
            ),
        );
        let count = picture
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[..3].iter().any(|&channel| channel > 6))
            .count();
        (count, picture)
    };
    let (aim_lit, aim_start) = lit(LineStyle::Aim, 0.0);
    let (attack_lit, _) = lit(LineStyle::Attack, 0.0);
    let (_, aim_later) = lit(LineStyle::Aim, 1.5);
    assert!(
        aim_lit > attack_lit,
        "the sunburst lights more of the quad than a combat head: {aim_lit} vs {attack_lit}"
    );
    assert_ne!(
        aim_start.pixels, aim_later.pixels,
        "the sunburst's rays turn over time"
    );
}

fn mean_radius(picture: &Picture) -> f64 {
    let width = picture.width;
    let height = u32::try_from(picture.pixels.len() / 4).expect("pixel count") / width;
    let cx = (f64::from(width) - 1.0) * 0.5;
    let cy = (f64::from(height) - 1.0) * 0.5;
    let mut weighted = 0.0_f64;
    let mut total = 0.0_f64;
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = picture.at(x, y);
            let lum = f64::from(r) + f64::from(g) + f64::from(b);
            if lum > 0.0 {
                let dx = f64::from(x) - cx;
                let dy = f64::from(y) - cy;
                weighted += lum * dx.hypot(dy);
                total += lum;
            }
        }
    }
    if total == 0.0 { 0.0 } else { weighted / total }
}

#[test]
fn probe_vfx_expands_ring_with_progress_and_respects_tint_and_fade() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(140.0, 140.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let tint = [255, 88, 46, 255];
    let early = render_vfx(
        &mut renderer,
        Draw::vfx(tf, tint, Vfx::Probe, [0.1, 1.0, 0.2, 1.0]),
    );
    let mid = render_vfx(
        &mut renderer,
        Draw::vfx(tf, tint, Vfx::Probe, [0.5, 1.0, 0.2, 1.0]),
    );
    let late = render_vfx(
        &mut renderer,
        Draw::vfx(tf, tint, Vfx::Probe, [0.9, 1.0, 0.2, 1.0]),
    );

    for (label, pic) in [("early", &early), ("mid", &mid), ("late", &late)] {
        let [r, g, b] = channel_sums(pic);
        assert!(
            r > 20_000 && r > g && g > b,
            "{label} probe lights up in warm red-orange tint: {:?}",
            [r, g, b]
        );
        for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
            assert_eq!(
                pic.at(x, y),
                [0, 0, 0],
                "{label} corner ({x}, {y}) stays dark"
            );
        }
    }

    let r_early = mean_radius(&early);
    let r_mid = mean_radius(&mid);
    let r_late = mean_radius(&late);
    assert!(
        r_early + 8.0 < r_mid && r_mid + 8.0 < r_late,
        "ring radius expands with progress: early={r_early:.1}, mid={r_mid:.1}, late={r_late:.1}"
    );

    let faded = render_vfx(
        &mut renderer,
        Draw::vfx(tf, tint, Vfx::Probe, [0.5, 0.0, 0.2, 1.0]),
    );
    assert_eq!(channel_sums(&faded), [0, 0, 0], "zero fade draws nothing");
}

#[test]
fn settle_vfx_renders_mana_tiers_and_flying_wind() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(160.0, 216.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let tint = [255, 198, 127, 255];
    let sm = render_vfx(
        &mut renderer,
        Draw::vfx_styled(tf, tint, Vfx::Settle, 0, [0.22, 1.0, 0.3, 1.35]),
    );
    let lg = render_vfx(
        &mut renderer,
        Draw::vfx_styled(tf, tint, Vfx::Settle, 2, [0.22, 1.0, 0.3, 1.35]),
    );
    let fly = render_vfx(
        &mut renderer,
        Draw::vfx_styled(tf, tint, Vfx::Settle, 3, [0.22, 1.0, 0.3, 1.35]),
    );

    let [sr, sg, sb] = channel_sums(&sm);
    let [lr, lg_c, _] = channel_sums(&lg);
    let [_, _, fb] = channel_sums(&fly);
    assert!(
        sr > 20_000 && sr > sg && sg > sb,
        "warm dust: {sr},{sg},{sb}"
    );
    assert!(lr > sr && lg_c > sg, "large tier throws brighter dust");
    assert!(
        fb > sb,
        "flying variant adds cooler wind wisps: {fb} > {sb}"
    );
}

#[test]
fn highlight_shimmer_and_pop_render_cyan_outlines_with_clean_edges() {
    let mut renderer = enhanced();
    let shimmer_tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(100.0, 132.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let pop_tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(112.0, 144.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let cyan = [51, 220, 254, 255];
    let t0 = render_vfx(
        &mut renderer,
        Draw::vfx_styled(
            shimmer_tf,
            cyan,
            Vfx::HighlightShimmer,
            0,
            [0.0, 1.0, 0.2, 1.32],
        ),
    );
    let t1 = render_vfx(
        &mut renderer,
        Draw::vfx_styled(
            shimmer_tf,
            cyan,
            Vfx::HighlightShimmer,
            0,
            [1.4, 1.0, 0.2, 1.32],
        ),
    );
    let pop = render_vfx(
        &mut renderer,
        Draw::vfx_styled(pop_tf, cyan, Vfx::HighlightPop, 0, [0.22, 1.0, 0.2, 1.29]),
    );

    for (label, pic) in [("shimmer", &t0), ("pop", &pop)] {
        let [r, g, b] = channel_sums(pic);
        assert!(
            g > 40_000 && b > 40_000 && g > r && b > r,
            "{label} renders saturated cyan-mint: {:?}",
            [r, g, b]
        );
        assert_eq!(
            pic.at(100, 100),
            [0, 0, 0],
            "{label} keeps card center clear"
        );
        for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
            assert_eq!(
                pic.at(x, y),
                [0, 0, 0],
                "{label} corner ({x},{y}) stays dark"
            );
        }
    }
    assert_ne!(t0.pixels, t1.pixels, "shimmer animates smoothly over time");
}

#[test]
fn mythic_arrival_vfx_renders_tinted_glow_flare_and_smolder() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(220.0, 297.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let blue = render_vfx(
        &mut renderer,
        Draw::vfx(
            tf,
            [64, 168, 255, 255],
            Vfx::PrismaticArrival,
            [0.22, 1.0, 0.3, 1.35],
        ),
    );
    let red = render_vfx(
        &mut renderer,
        Draw::vfx(
            tf,
            [255, 88, 46, 255],
            Vfx::PrismaticArrival,
            [0.22, 1.0, 0.3, 1.35],
        ),
    );
    let late = render_vfx(
        &mut renderer,
        Draw::vfx(
            tf,
            [64, 168, 255, 255],
            Vfx::PrismaticArrival,
            [0.72, 1.0, 0.3, 1.35],
        ),
    );

    let [br, _, bb] = channel_sums(&blue);
    let [rr, _, rb] = channel_sums(&red);
    let [_, _, lb] = channel_sums(&late);
    assert!(bb > br && bb > 25_000, "blue mythic glow: {br},{bb}");
    assert!(rr > rb && rr > 25_000, "red mythic glow: {rr},{rb}");
    assert!(
        lb > 1_000 && lb < bb,
        "smoldering residue lingers and fades: {lb} < {bb}"
    );
}

#[test]
fn mana_birth_and_hit_take_the_mana_color_and_stay_inside_their_quads() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let blue = [64, 168, 255, 255];
    let red = [255, 88, 46, 255];
    let shade = |renderer: &mut vellum_render::Renderer, kind, tint, t| {
        render_vfx(renderer, Draw::vfx(tf, tint, kind, [t, 1.0, 0.4, 1.0]))
    };
    for kind in [Vfx::PulseRelease, Vfx::PulseImpact] {
        let [br, _, bb] = channel_sums(&shade(&mut renderer, kind, blue, 0.2));
        let [rr, _, rb] = channel_sums(&shade(&mut renderer, kind, red, 0.2));
        assert!(bb > br && rr > rb, "{kind:?} takes the mana's color");
        let pic = shade(&mut renderer, kind, blue, 0.2);
        for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
            assert_eq!(
                pic.at(x, y),
                [0, 0, 0],
                "{kind:?} corner ({x},{y}) stays dark"
            );
        }
        let late = channel_sums(&shade(&mut renderer, kind, blue, 0.98));
        let early = channel_sums(&shade(&mut renderer, kind, blue, 0.2));
        assert!(
            late.iter().sum::<u64>() * 10 < early.iter().sum::<u64>(),
            "{kind:?} is nearly gone by its end: {late:?} against {early:?}"
        );
    }
    let hit = shade(&mut renderer, Vfx::PulseImpact, red, 0.08);
    let [r, g, b] = hit.at(100, 100);
    assert!(
        r > 200 && g > 200 && b > 150,
        "the hit's flare is white in the middle: {:?}",
        [r, g, b]
    );
}

#[test]
fn stack_flares_stay_inside_their_quads_flash_gold_and_are_gone_by_their_end() {
    let mut renderer = enhanced();
    // A quad 1.7 card widths across and 1.4 times as tall as wide, as the effect files draw it.
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let gold = [255, 205, 100, 255];
    let grey = [190, 192, 200, 255];
    let shade = |renderer: &mut vellum_render::Renderer, kind, tint, t| {
        render_vfx(renderer, Draw::vfx(tf, tint, kind, [t, 1.0, 1.4, 1.0]))
    };
    for (kind, tint) in [(Vfx::StackEnter, gold), (Vfx::StackExit, grey)] {
        let pic = shade(&mut renderer, kind, tint, 0.2);
        for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
            assert_eq!(
                pic.at(x, y),
                [0, 0, 0],
                "{kind:?} corner ({x},{y}) stays dark"
            );
        }
        let late = channel_sums(&shade(&mut renderer, kind, tint, 0.98));
        let early = channel_sums(&pic);
        assert!(
            late.iter().sum::<u64>() * 10 < early.iter().sum::<u64>(),
            "{kind:?} is nearly gone by its end: {late:?} against {early:?}"
        );
    }
    // The arrival's flash is gold, though its rim runs white: red leads green, green leads blue.
    let [r, g, b] = channel_sums(&shade(&mut renderer, Vfx::StackEnter, gold, 0.05));
    assert!(
        r > g && g * 10 > b * 12,
        "the flash is gold: {:?}",
        [r, g, b]
    );
    // The flash is up at once and gone by the half, while the exit's puff is dimmer than it.
    let flash = channel_sums(&shade(&mut renderer, Vfx::StackEnter, gold, 0.05));
    let spent = channel_sums(&shade(&mut renderer, Vfx::StackEnter, gold, 0.6));
    assert!(spent.iter().sum::<u64>() * 3 < flash.iter().sum::<u64>());
    let puff = channel_sums(&shade(&mut renderer, Vfx::StackExit, grey, 0.05));
    assert!(puff.iter().sum::<u64>() < flash.iter().sum::<u64>());
}

#[test]
fn mythic_stack_aura_hugs_the_card_in_its_colors_and_its_burst_fades() {
    let mut renderer = enhanced();
    // A card 120 wide padded by 0.22 of its width on each side, and 0.55 for the burst.
    let aura_size = Vec3::new(120.0 * 1.44, 120.0 * 1.397 + 120.0 * 0.44, 1.0);
    let burst_size = Vec3::new(120.0 * 2.1, 120.0 * 1.397 + 120.0 * 1.1, 1.0);
    let place = |size: Vec3| {
        Affine3A::from_scale_rotation_translation(size, Quat::IDENTITY, Vec3::new(0.0, 0.0, 1.0))
    };
    let aspect = |size: Vec3| size.y / size.x;
    let blue = [64, 168, 255, 255];
    let violet = [154, 92, 214, 255];
    let aura = |renderer: &mut vellum_render::Renderer, tint, t| {
        let draw = Draw::vfx(
            place(aura_size),
            tint,
            Vfx::PrismaticAura,
            [t, 1.0, 0.3, aspect(aura_size)],
        );
        render_vfx(renderer, draw)
    };
    let [br, _, bb] = channel_sums(&aura(&mut renderer, blue, 12.0));
    let [vr, vg, _] = channel_sums(&aura(&mut renderer, violet, 12.0));
    assert!(
        bb > br && bb > 20_000,
        "a blue spell's aura is blue: {br},{bb}"
    );
    assert!(vr > vg, "a black spell's aura is violet: {vr},{vg}");
    let early = aura(&mut renderer, blue, 12.0);
    // The card's face stays readable: its middle takes almost no light.
    let [r, g, b] = early.at(100, 100);
    assert!(
        r + g + b < 60,
        "the card's middle stays clear: {:?}",
        [r, g, b]
    );
    assert_ne!(
        early.pixels,
        aura(&mut renderer, blue, 13.3).pixels,
        "the aura moves as it loops"
    );
    let burst = |renderer: &mut vellum_render::Renderer, t| {
        let draw = Draw::vfx(
            place(burst_size),
            blue,
            Vfx::PrismaticOutro,
            [t, 1.0, 0.3, aspect(burst_size)],
        );
        channel_sums(&render_vfx(renderer, draw))
            .iter()
            .sum::<u64>()
    };
    let flash = burst(&mut renderer, 0.1);
    let end = burst(&mut renderer, 0.97);
    assert!(flash > 30_000, "the burst flares: {flash}");
    assert!(
        end * 10 < flash,
        "the burst is nearly gone by its end: {end} against {flash}"
    );
}

#[test]
fn bolt_flashes_fly_front_first_and_fade_in_the_spells_colors() {
    let mut renderer = enhanced();
    let violet = [154, 92, 214, 255];
    let square = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let flash = |renderer: &mut vellum_render::Renderer, kind, t| {
        render_vfx(
            renderer,
            Draw::vfx(square, violet, kind, [t, 1.0, 0.4, 1.0]),
        )
    };
    for kind in [Vfx::BoltBirth, Vfx::BoltHit] {
        let early = flash(&mut renderer, kind, 0.12);
        for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
            assert_eq!(
                early.at(x, y),
                [0, 0, 0],
                "{kind:?} corner ({x},{y}) stays dark"
            );
        }
        let [r, g, _] = channel_sums(&early);
        assert!(r > g, "{kind:?} takes a black spell's violet: {r},{g}");
        let late = channel_sums(&flash(&mut renderer, kind, 0.98));
        let early = channel_sums(&early);
        assert!(
            late.iter().sum::<u64>() * 10 < early.iter().sum::<u64>(),
            "{kind:?} is nearly gone by its end: {late:?} against {early:?}"
        );
    }
    // The hit's white flash is up at once, brighter than what lingers after it.
    let struck = channel_sums(&flash(&mut renderer, Vfx::BoltHit, 0.05));
    let lingers = channel_sums(&flash(&mut renderer, Vfx::BoltHit, 0.5));
    assert!(
        lingers.iter().sum::<u64>() * 2 < struck.iter().sum::<u64>(),
        "the flash outshines what lingers: {struck:?} against {lingers:?}"
    );

    // The head: a quad 180 long along x and 60 across, its front at four fifths of the way.
    let long = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 60.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let head = render_vfx(
        &mut renderer,
        Draw::vfx(long, violet, Vfx::Bolt, [0.5, 1.0, 0.4, 60.0 / 180.0]),
    );
    let brightness = |x: u32| {
        let [r, g, b] = head.at(x, 100);
        u32::from(r) + u32::from(g) + u32::from(b)
    };
    // The picture is 200 across, the quad's x from 10 to 190: its front is near 154.
    assert!(
        brightness(150) > brightness(60),
        "the bolt is brightest at its front: {} against {}",
        brightness(150),
        brightness(60)
    );
    assert!(
        brightness(150) > 300,
        "its front is hot: {}",
        brightness(150)
    );
    assert_eq!(
        head.at(199, 100),
        [0, 0, 0],
        "nothing lies ahead of its quad"
    );
}

#[test]
fn bounce_burst_stays_inside_its_quad_runs_warm_and_is_gone_by_its_end() {
    let mut renderer = enhanced();
    // A quad 2.4 card widths across and square, as the effect file draws it.
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let fire = [255, 128, 48, 255];
    let shade = |renderer: &mut vellum_render::Renderer, t| {
        render_vfx(
            renderer,
            Draw::vfx(tf, fire, Vfx::Bounce, [t, 1.0, 1.0, 1.0]),
        )
    };
    let pic = shade(&mut renderer, 0.15);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(pic.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let [r, g, b] = channel_sums(&pic);
    assert!(r > g && g > b, "the burst runs warm: {:?}", [r, g, b]);
    let late = channel_sums(&shade(&mut renderer, 0.98));
    assert!(late.iter().sum::<u64>() * 10 < [r, g, b].iter().sum::<u64>());
}

#[test]
fn scry_glow_stays_inside_its_quad_runs_blue_and_its_burst_is_gone_by_its_end() {
    let mut renderer = enhanced();
    // A quad 2.2 card widths across and square, as the library glow draws it.
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let blue = [130, 190, 255, 255];
    let mut shade =
        |kind, t| render_vfx(&mut renderer, Draw::vfx(tf, blue, kind, [t, 1.0, 0.3, 1.0]));
    let looped = shade(Vfx::PileGlow, 0.7);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(looped.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let [r, g, b] = channel_sums(&looped);
    assert!(b > g && g > r, "the loop runs blue: {:?}", [r, g, b]);
    let burst = channel_sums(&shade(Vfx::PileGlowEnd, 0.12));
    assert!(burst[2] > burst[0], "the burst runs blue: {burst:?}");
    let late = channel_sums(&shade(Vfx::PileGlowEnd, 0.99));
    assert!(late.iter().sum::<u64>() * 10 < burst.iter().sum::<u64>());
}

#[test]
fn life_gain_stays_inside_its_quad_runs_green_and_grows_with_the_gain() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let green = [127, 224, 138, 255];
    let mut shade = |style, t| {
        let mut draw = Draw::vfx(tf, green, Vfx::LifeUp, [t, 1.0, 0.3, 1.0]);
        draw.uv[3] = style;
        render_vfx(&mut renderer, draw)
    };
    let small = shade(0, 0.4);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(small.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let [r, g, b] = channel_sums(&small);
    assert!(
        g > r && g > b,
        "the rising ring runs green: {:?}",
        [r, g, b]
    );
    let large = channel_sums(&shade(2, 0.4)).iter().sum::<u64>();
    assert!(
        large > [r, g, b].iter().sum::<u64>(),
        "a large gain is brighter"
    );
    let late = channel_sums(&shade(1, 0.999)).iter().sum::<u64>();
    assert!(late * 10 < large, "the effect is gone by its end");
}

#[test]
fn life_loss_flare_stays_inside_its_quad_runs_warm_and_is_gone_by_its_end() {
    let mut renderer = enhanced();
    // A quad 2.6 avatar widths across and square, as the effect file draws it.
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let red = [255, 120, 85, 255];
    let mut shade = |t| {
        render_vfx(
            &mut renderer,
            Draw::vfx(tf, red, Vfx::LifeLoss, [t, 1.0, 1.0, 1.0]),
        )
    };
    let early = shade(0.12);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(early.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let [r, g, b] = channel_sums(&early);
    assert!(r > g && g > b, "the flare runs warm: {:?}", [r, g, b]);
    let late = channel_sums(&shade(0.98));
    assert!(late.iter().sum::<u64>() * 10 < [r, g, b].iter().sum::<u64>());
}

#[test]
fn result_banner_flashes_a_flare_raises_an_emblem_and_is_gone_by_two_seconds() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 65.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let gold = [255, 196, 92, 255];
    let mut shade = |t| {
        render_vfx(
            &mut renderer,
            Draw::vfx(tf, gold, Vfx::ResultBanner, [t, 1.0, 0.0, 0.36]),
        )
    };
    let opening = shade(0.05);
    let [r, g, b] = channel_sums(&opening);
    assert!(r > g && g > b, "the banner runs gold: {:?}", [r, g, b]);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(opening.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let held = channel_sums(&shade(0.9)).iter().sum::<u64>();
    assert!(held > 0, "the emblem holds");
    let late = channel_sums(&shade(1.99)).iter().sum::<u64>();
    assert!(late * 20 < held, "the banner is gone by its end");
}

#[test]
fn pick_burst_stays_inside_its_quad_runs_gold_and_is_gone_by_its_end() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let gold = [255, 205, 96, 255];
    let mut shade = |t| {
        render_vfx(
            &mut renderer,
            Draw::vfx_styled(tf, gold, Vfx::SelectBurst, 1, [t, 1.0, 0.3, 1.0]),
        )
    };
    let early = shade(0.2);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(early.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let [r, g, b] = channel_sums(&early);
    assert!(r > g && g > b, "the burst runs gold: {:?}", [r, g, b]);
    let late = channel_sums(&shade(0.999)).iter().sum::<u64>();
    assert!(late * 10 < [r, g, b].iter().sum::<u64>(), "gone by its end");
}

#[test]
fn defeat_burst_stays_inside_its_quad_runs_its_cause_color_and_clears_during_the_dwell() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let mut shade = |style, t| {
        let mut draw = Draw::vfx(tf, [255, 255, 255, 255], Vfx::Defeat, [t, 1.0, 0.3, 1.0]);
        draw.uv[3] = style;
        render_vfx(&mut renderer, draw)
    };
    let life = shade(0, 0.1);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(life.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let [r, _, b] = channel_sums(&life);
    assert!(r > b, "a loss of life bursts red: {:?}", [r, b]);
    let [r, _, b] = channel_sums(&shade(1, 0.3));
    assert!(b > r, "an empty library runs blue: {:?}", [r, b]);
    // Lethal combat used to leave glowing debris around the loser through the dwell.
    assert_eq!(channel_sums(&shade(0, 0.40)), [0; 3]);
    assert_eq!(channel_sums(&shade(1, 0.50)), [0; 3]);
}

/// The lowest row with a lit pixel in columns `from..to` of a 200 by 200 picture.
fn lowest_lit_row(picture: &Picture, from: usize, to: usize) -> Option<usize> {
    (0..200).rev().find(|&row| {
        (from..to).any(|column| {
            let at = (row * 200 + column) * 4;
            picture.pixels[at..at + 3]
                .iter()
                .any(|&channel| channel > 12)
        })
    })
}

/// The attacker chevron has a glow along the top edge of its card, so its lowest lit row is
/// in the middle of the card's width, as well as at the corners, where the V ends.
#[test]
fn attacker_chevron_glows_along_the_card_top_edge() {
    let mut renderer = enhanced();
    let picture = render_vfx(
        &mut renderer,
        placed_vfx(
            Vfx::Chevron,
            100.0,
            25.0,
            vfx::CHEVRON_PAD,
            [0.5, 1.0, 0.2, 0.25],
        ),
    );
    let overall = lowest_lit_row(&picture, 0, 200).expect("the chevron is lit");
    let middle = lowest_lit_row(&picture, 90, 110).expect("the middle is lit");
    assert!(
        middle + 3 >= overall,
        "the edge glow reaches the card edge in the middle: middle {middle}, overall {overall}"
    );
}

/// The light in rows `rows` of `picture`, summed over its channels.
fn rows_light(picture: &Picture, rows: std::ops::Range<u32>) -> u64 {
    let mut sum = 0;
    for y in rows {
        for x in 0..picture.width {
            sum += picture.at(x, y).iter().map(|&c| u64::from(c)).sum::<u64>();
        }
    }
    sum
}

#[test]
fn turn_frame_runs_in_its_tint_stays_inside_its_quad_and_grows_spikes_in_combat() {
    let mut renderer = enhanced();
    // A quad twice as wide as it is tall, as the life orb's turn glow draws it.
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(190.0, 95.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let mut shade = |tint, style, combat| {
        render_vfx(
            &mut renderer,
            Draw::vfx_styled(tf, tint, Vfx::TurnFrame, style, [0.7, 1.0, combat, 0.5]),
        )
    };
    let orange = shade([255, 128, 24, 255], 0, 0.0);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199), (3, 100), (196, 100)] {
        assert_eq!(orange.at(x, y), [0, 0, 0], "({x},{y}) stays dark");
    }
    let [r, g, b] = channel_sums(&orange);
    assert!(
        r > g && g > b,
        "the viewer's turn glow runs orange: {:?}",
        [r, g, b]
    );
    let [r, g, b] = channel_sums(&shade([40, 160, 255, 255], 0, 0.0));
    assert!(
        b > g && g > r,
        "the opponent's turn glow runs blue: {:?}",
        [r, g, b]
    );
    let calm = channel_sums(&orange).iter().sum::<u64>();
    let fighting = channel_sums(&shade([255, 128, 24, 255], 1, 1.0))
        .iter()
        .sum::<u64>();
    assert!(
        fighting * 20 > calm * 21,
        "combat spikes add light: {calm} -> {fighting}"
    );
}

#[test]
fn decision_glow_fans_up_in_gold_inside_its_quad() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(190.0, 177.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let gold = [255, 226, 168, 255];
    let mut shade = |intro| {
        render_vfx(
            &mut renderer,
            Draw::vfx(
                tf,
                gold,
                Vfx::DecisionGlow,
                [0.7, 1.0, intro, 177.0 / 190.0],
            ),
        )
    };
    let settled = shade(5.0);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(settled.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let [r, g, b] = channel_sums(&settled);
    assert!(r > g && g > b, "the rays run pale gold: {:?}", [r, g, b]);
    // The orb's core sits low in the quad, about rows 128 to 174, and the rays fan up from it:
    // a row above the core is lit far more than a row below it.
    let (above, below) = (
        rows_light(&settled, 0..120) / 120,
        rows_light(&settled, 176..200) / 24,
    );
    assert!(
        above > below * 3,
        "the rays fan up: {above} a row above, {below} below"
    );
}

#[test]
fn death_burst_stays_inside_its_quad_flashes_first_and_is_gone_by_its_end() {
    let mut renderer = enhanced();
    // A quad 2.2 card widths across and square, as the effect file draws it.
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(180.0, 180.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let violet = [154, 92, 214, 255];
    let shade = |renderer: &mut vellum_render::Renderer, t| {
        render_vfx(
            renderer,
            Draw::vfx(tf, violet, Vfx::Death, [t, 1.0, 1.0, 1.0]),
        )
    };
    let flash = shade(&mut renderer, 0.04);
    for (x, y) in [(0, 0), (199, 0), (0, 199), (199, 199)] {
        assert_eq!(flash.at(x, y), [0, 0, 0], "corner ({x},{y}) stays dark");
    }
    let bright = channel_sums(&flash).iter().sum::<u64>();
    let [r, g, b] = channel_sums(&shade(&mut renderer, 0.5));
    assert!(
        b > g && r > g,
        "the wisps take the card's violet: {:?}",
        [r, g, b]
    );
    assert!(r + g + b < bright, "the flash is the brightest part");
    let late = channel_sums(&shade(&mut renderer, 0.99));
    assert!(late.iter().sum::<u64>() * 10 < bright);
}

#[test]
fn death_edge_glows_only_where_the_card_is_breaking_up() {
    let mut renderer = enhanced();
    // A quad the card's own size, 63 by 88.
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(126.0, 176.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let violet = [154, 92, 214, 255];
    let aspect = 88.0 / 63.0;
    let pic = render_vfx(
        &mut renderer,
        Draw::vfx(tf, violet, Vfx::DeathEdge, [0.5, 1.0, 1.0, aspect]),
    );
    // Halfway, the card is gone above its middle and whole near its bottom; the rim lies
    // between them.
    // The quad runs from about pixel 12 to 188 down the picture, so these rows are a tenth, 0.62
    // and 0.95 of the way down the card.
    let row = |y: u32| (40..160).map(|x| u64::from(pic.at(x, y)[2])).sum::<u64>();
    let (top, middle, bottom) = (row(30), row(121), row(179));
    assert!(
        middle > 4 * (top + 1),
        "rim {middle} over the burned part {top}"
    );
    assert!(
        middle > 4 * (bottom + 1),
        "rim {middle} over the whole part {bottom}"
    );
}

#[test]
fn ambient_shafts_add_warm_light_from_the_top_left_that_sways_and_never_darkens() {
    let mut renderer = enhanced();
    // A quad covering the whole picture, as the table's ambient layer covers the window.
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(400.0, 400.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let warm = [255, 226, 170, 60];
    let mut shade = |t| {
        render_vfx(
            &mut renderer,
            Draw::vfx(tf, warm, Vfx::Ambient, [t, 1.0, 0.17, 1.0]),
        )
    };
    let early = shade(2.0);
    let [r, g, b] = channel_sums(&early);
    assert!(
        r > g && g > b && b > 0,
        "the light runs warm: {:?}",
        [r, g, b]
    );
    let quadrant = |picture: &Picture, x0: u32, y0: u32| {
        let mut sum = 0_u64;
        for y in y0..y0 + 100 {
            for x in x0..x0 + 100 {
                sum += picture.at(x, y).iter().map(|&c| u64::from(c)).sum::<u64>();
            }
        }
        sum
    };
    // The shafts slant in from the top left, so the bottom left corner, beside the fan, stays
    // darker than the middle they cross.
    assert!(quadrant(&early, 50, 50) > quadrant(&early, 0, 100) * 2);
    let late = shade(6.5);
    assert_ne!(early.pixels, late.pixels, "the shafts move");
    // The light is faint: no pixel comes near white.
    assert!(early.pixels.iter().all(|&c| c < 200 || c == 255));
}

#[test]
fn an_ambient_mote_is_a_warm_dot_that_fades_out_before_its_quad_edge() {
    let mut renderer = enhanced();
    let tf = Affine3A::from_scale_rotation_translation(
        Vec3::new(120.0, 120.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let mote = render_vfx(
        &mut renderer,
        Draw::vfx(
            tf,
            [255, 214, 140, 200],
            Vfx::AmbientMote,
            [0.3, 1.0, 0.5, 1.0],
        ),
    );
    let [r, g, b] = mote.at(100, 100);
    assert!(
        r > g && g > b && r > 120,
        "a warm hot core: {:?}",
        [r, g, b]
    );
    for (x, y) in [(41, 100), (159, 100), (100, 41), (100, 159)] {
        assert_eq!(
            mote.at(x, y),
            [0, 0, 0],
            "({x},{y}) at the quad's edge stays dark"
        );
    }
}
