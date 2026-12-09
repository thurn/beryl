//! Dashed target ribbon and double-chevron arrowhead drawn for an opponent's target arrow when
//! Colourblind indicators are on in the Baseline tier.

use glam::Vec2;

use super::arrows::{Lengths, RIBBON, Sample, Shine, smooth, strip_piece, tinted};
use kit_frame::frame::{Band, FrameBuilder, sprites};
use kit_fx::effects::line_vfx::{Section, sections};
use kit_space::camera::Camera;

/// Share of the wing's tip half-width kept at the outer end of each chevron wing.
const WING_TIP_TAPER: f32 = 0.35;

/// Writes a dashed shaft along `cuts` up to the head region, followed by a double-chevron head
/// built from tapered glow strips matching the ribbon's body, halo and core.
pub(super) fn write(
    camera: &Camera,
    cuts: &[Sample; RIBBON + 1],
    whole: f32,
    lengths: Lengths<'_>,
    (shine, band): (Shine, Band),
    builder: &mut FrameBuilder<'_>,
) {
    let light = lengths.light;
    let arrow = light.arrow;
    let wide = lengths.wide;
    let pixel = lengths.scale;
    let body_tint = tinted(shine.tone, shine.strength);
    let core_tint = tinted(shine.core, shine.strength);

    let head_len = (arrow.chevron_spacing + arrow.chevron_back) * wide;
    let shaft_end = (whole - head_len).max(0.0);
    if shaft_end > 0.0 {
        write_dashed_shaft(
            camera,
            cuts,
            whole,
            shaft_end,
            lengths,
            (body_tint, core_tint, band),
            builder,
        );
    }

    let front = sample_at(cuts, whole);
    let rear_arc = (whole - arrow.chevron_spacing * wide).max(0.0);
    let rear = sample_at(cuts, rear_arc);
    for (tip, dir) in [rear, front] {
        write_chevron(
            camera,
            tip,
            dir,
            lengths,
            pixel,
            (body_tint, core_tint, band),
            builder,
        );
    }
}

/// Slices the shaft portion (`[0, shaft_end]`) of `cuts` into alternating dashes and gaps,
/// anchored at `shaft_end` with a gap immediately behind the rear chevron.
fn write_dashed_shaft(
    camera: &Camera,
    cuts: &[Sample; RIBBON + 1],
    whole: f32,
    shaft_end: f32,
    lengths: Lengths<'_>,
    (body_tint, core_tint, band): ([u8; 4], [u8; 4], Band),
    builder: &mut FrameBuilder<'_>,
) {
    let light = lengths.light;
    let pixel = lengths.scale;
    let dash_len = light.arrow.dash * 2.0 * lengths.wide;
    let gap_len = light.arrow.gap * 2.0 * lengths.wide;
    let period = dash_len + gap_len;
    if period <= 0.0 || dash_len <= 0.0 {
        return;
    }

    let middle = (cuts[RIBBON / 2].0, cuts[RIBBON / 2 + 1].0);
    let flip = if middle.1.x - middle.0.x < 0.0 {
        -1.0
    } else {
        1.0
    };
    let lean = light.glow.core_lean;
    let reach_pixels = light.glow.reach_pixels * pixel;
    let body_sections = sections(cuts.map(|(at, arc, half)| {
        let reach = light.glow.reach_share * half + reach_pixels;
        let narrowed = smooth(0.0, reach_pixels, arc) * smooth(0.0, reach_pixels, whole - arc);
        (at, reach * narrowed.max(0.02))
    }));
    let columns = cuts.map(|(_, _, half)| {
        sprites::ribbon_lit_column(half / (light.glow.reach_share * half + reach_pixels))
    });
    let core = sections(std::array::from_fn(|index| {
        let (at, arc, half) = cuts[index];
        let tangent = body_sections[index].tangent;
        let up = Vec2::new(tangent.y, -tangent.x) * flip;
        let fade = smooth(0.0, light.glow.fade_pixels * pixel, arc);
        let width = half * fade * light.glow.core_reach;
        (at + up * (lean * half * fade), width)
    }));

    for index in 0..RIBBON {
        let a0 = cuts[index].1;
        let a1 = cuts[index + 1].1;
        if a0 >= shaft_end || a1 <= a0 {
            continue;
        }
        let p1 = a1.min(shaft_end);
        let span = a1 - a0;
        let seg_dir = (cuts[index + 1].0 - cuts[index].0).normalize_or(Vec2::X);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a screen-length arrow holds at most a few hundred dashes"
        )]
        let (k_min, k_max) = (
            ((shaft_end - p1) / period).floor().max(0.0) as usize,
            ((shaft_end - a0) / period).floor().max(0.0) as usize,
        );
        for k in k_min..=k_max {
            #[expect(clippy::cast_precision_loss, reason = "a small dash index")]
            let kf = k as f32;
            let d_lo = kf * period + gap_len;
            let d_hi = (kf + 1.0) * period;
            let seg_a = a0.max(shaft_end - d_hi);
            let seg_b = p1.min(shaft_end - d_lo);
            if seg_b - seg_a <= 1e-3 {
                continue;
            }
            let t_a = ((seg_a - a0) / span).clamp(0.0, 1.0);
            let t_b = ((seg_b - a0) / span).clamp(0.0, 1.0);
            let cut_start = seg_a > a0 + 1e-4;
            let cut_end = seg_b < a1 - 1e-4;

            let near = lerp_u16(columns[index], columns[index + 1], t_a);
            let far = lerp_u16(columns[index], columns[index + 1], t_b);
            let ends = [
                lerp_section(
                    body_sections[index],
                    body_sections[index + 1],
                    t_a,
                    seg_dir,
                    cut_start,
                ),
                lerp_section(
                    body_sections[index],
                    body_sections[index + 1],
                    t_b,
                    seg_dir,
                    cut_end,
                ),
            ];
            let (ends, sprite) = if near <= far {
                (ends, sprites::ribbon_lit(near, far))
            } else {
                ([ends[1], ends[0]], sprites::ribbon_lit(far, near))
            };
            if let Some(draw) = strip_piece(camera, ends, body_tint, sprite) {
                builder.draw(band, draw);
            }
            let core_ends = [
                lerp_section(core[index], core[index + 1], t_a, seg_dir, cut_start),
                lerp_section(core[index], core[index + 1], t_b, seg_dir, cut_end),
            ];
            if let Some(draw) = strip_piece(camera, core_ends, core_tint, sprites::RIBBON_CORE) {
                builder.draw(band, draw);
            }
        }
    }
}

/// Draws one chevron centred at `tip`, pointing along `dir`, as two symmetric tapered glow wings
/// mitred together on the arrow's centreline.
fn write_chevron(
    camera: &Camera,
    tip: Vec2,
    dir: Vec2,
    lengths: Lengths<'_>,
    pixel: f32,
    (body_tint, core_tint, band): ([u8; 4], [u8; 4], Band),
    builder: &mut FrameBuilder<'_>,
) {
    let light = lengths.light;
    let arrow = light.arrow;
    let wide = lengths.wide;
    let normal = Vec2::new(-dir.y, dir.x);
    let span = arrow.chevron_span * wide;
    let back = arrow.chevron_back * wide;
    let wing_half = arrow.chevron_width * wide;
    let tail_half = wing_half * WING_TIP_TAPER;

    let reach_pixels = light.glow.reach_pixels * pixel;
    let tip_reach = light.glow.reach_share * wing_half + reach_pixels;
    let tail_reach = light.glow.reach_share * tail_half + reach_pixels;
    let tip_col = sprites::ribbon_lit_column(wing_half / tip_reach);
    let tail_col = sprites::ribbon_lit_column(tail_half / tail_reach);

    for side in [-1.0_f32, 1.0_f32] {
        let end = tip - dir * back + normal * (side * span);
        let way = (end - tip).normalize_or_zero();
        if way == Vec2::ZERO {
            continue;
        }
        // Mitre the start edge along `dir` (normal to `normal`) so both wings meet cleanly at
        // `tip`. Dividing by `|way.dot(normal)|` keeps the perpendicular wing thickness equal to
        // `tip_reach` (or `core_tip`).
        let cos = way.dot(normal).abs().max(0.2);
        let body_ends = [
            Section {
                at: tip,
                tangent: normal,
                half: tip_reach / cos,
            },
            Section {
                at: end,
                tangent: way,
                half: tail_reach,
            },
        ];
        let (ordered, sprite) = if tip_col <= tail_col {
            (body_ends, sprites::ribbon_lit(tip_col, tail_col))
        } else {
            (
                [body_ends[1], body_ends[0]],
                sprites::ribbon_lit(tail_col, tip_col),
            )
        };
        if let Some(draw) = strip_piece(camera, ordered, body_tint, sprite) {
            builder.draw(band, draw);
        }

        let core_tip = wing_half * light.glow.core_reach;
        let core_tail = tail_half * light.glow.core_reach;
        let core_ends = [
            Section {
                at: tip,
                tangent: normal,
                half: core_tip / cos,
            },
            Section {
                at: end,
                tangent: way,
                half: core_tail,
            },
        ];
        if let Some(draw) = strip_piece(camera, core_ends, core_tint, sprites::RIBBON_CORE) {
            builder.draw(band, draw);
        }
    }
}

/// Samples position and unit forward tangent along `cuts` at arc length `arc`.
fn sample_at(cuts: &[Sample; RIBBON + 1], arc: f32) -> (Vec2, Vec2) {
    let mut index = 0;
    while index + 1 < RIBBON && cuts[index + 1].1 < arc {
        index += 1;
    }
    let a0 = cuts[index].1;
    let a1 = cuts[index + 1].1;
    let t = if a1 > a0 {
        ((arc - a0) / (a1 - a0)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let at = cuts[index].0.lerp(cuts[index + 1].0, t);
    let dir = (cuts[index + 1].0 - cuts[index].0).normalize_or_zero();
    let dir = if dir == Vec2::ZERO {
        cuts.windows(2)
            .rev()
            .find_map(|pair| {
                let d = (pair[1].0 - pair[0].0).normalize_or_zero();
                (d != Vec2::ZERO).then_some(d)
            })
            .unwrap_or(Vec2::X)
    } else {
        dir
    };
    (at, dir)
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_u16(a: u16, b: u16, t: f32) -> u16 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "interpolated atlas column stays within u16::MIN..=u16::MAX"
    )]
    let value = lerp_f32(f32::from(a), f32::from(b), t).round().max(0.0) as u16;
    value
}

fn lerp_section(from: Section, to: Section, t: f32, seg_dir: Vec2, square: bool) -> Section {
    let at = from.at.lerp(to.at, t);
    let half = lerp_f32(from.half, to.half, t);
    let tangent = if square {
        seg_dir
    } else if t <= 0.5 {
        from.tangent
    } else {
        to.tangent
    };
    Section { at, tangent, half }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::arrows::{Cut, ribbon_style, write_ribbon};
    use glam::Vec3;
    use kit_base::atlas::Tier;
    use kit_base::data::Card;
    use kit_base::data::light::Light;
    use kit_base::geometry::Window;
    use kit_base::palette::Palette;
    use kit_frame::frame::{Frame, FrameBuilder, Material};
    use kit_space::camera::CameraData;
    use vellum_protocol::script::Arrow;

    fn test_camera() -> Camera {
        let card = Card::parse(include_str!("../../../../../data/client/card.json")).unwrap();
        let data = CameraData {
            pitch_degrees: 24.0,
            fov_degrees: 36.0,
            target: Vec3::ZERO,
            required: [Vec2::new(-500.0, -300.0), Vec2::new(500.0, 300.0)],
            card,
        };
        Camera::fit(data, Window::default())
    }

    fn draw_arrow(
        light: &Light,
        camera: &Camera,
        arrow: Arrow,
        colourblind: bool,
    ) -> (Cut, usize, usize) {
        let palette = Palette::of(colourblind);
        let (cut, wide, shine) = ribbon_style((light, palette), arrow, false, colourblind, 1.0);
        let lengths = Lengths {
            wide,
            scale: 1.0,
            light,
        };
        let points = [
            Vec2::new(200.0, 500.0),
            Vec2::new(350.0, 320.0),
            Vec2::new(550.0, 260.0),
            Vec2::new(720.0, 220.0),
        ];
        let mut frame = Frame::with_capacity(8, 128, 64);
        frame.set_colourblind(colourblind);
        let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, Vec2::new(63.0, 88.0));
        write_ribbon(
            camera,
            &points,
            cut,
            lengths,
            (shine, Band::Glows),
            &mut builder,
        );
        let frame = builder.finish();
        let body = frame
            .draws
            .iter()
            .filter(|draw| {
                draw.material == Material::Glow as u8
                    && draw.tint[..3] == shine.tone[..3]
                    && draw.tint[3] > 0
            })
            .count();
        let core = frame
            .draws
            .iter()
            .filter(|draw| {
                draw.material == Material::Glow as u8
                    && draw.tint[..3] == shine.core[..3]
                    && draw.tint[3] > 0
            })
            .count();
        (cut, body, core)
    }

    #[test]
    fn opposing_arrow_uses_dashed_double_chevron_only_when_colourblind() {
        let light = Light::parse(include_str!("../../../../../data/client/light.json")).unwrap();
        let camera = test_camera();

        let (off_cut, off_body, off_core) =
            draw_arrow(&light, &camera, Arrow::HostileTarget, false);
        assert_eq!(off_cut, Cut::Arrow);
        assert_eq!(off_body, RIBBON);
        assert_eq!(off_core, RIBBON);

        let (on_cut, on_body, on_core) = draw_arrow(&light, &camera, Arrow::HostileTarget, true);
        assert_eq!(on_cut, Cut::DoubleChevron);
        assert!(on_body > 4, "dashed shaft plus four double-chevron wings");
        assert!(
            on_core > 4 && on_core <= on_body,
            "core pieces ({on_core}) match body pieces ({on_body}), omitting only tail-faded slivers"
        );
        assert_ne!(
            on_body, RIBBON,
            "dashed hostile arrow with double-chevron head emits a distinct piece count"
        );

        let (friendly_cut, friendly_body, friendly_core) =
            draw_arrow(&light, &camera, Arrow::FriendlyTarget, true);
        assert_eq!(friendly_cut, Cut::Arrow);
        assert_eq!(friendly_body, RIBBON);
        assert_eq!(friendly_core, RIBBON);
    }
}
