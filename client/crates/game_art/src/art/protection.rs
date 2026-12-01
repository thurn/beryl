//! The crest drawn around the life orb. The HUD supplies its anchor and age.

use glam::{Affine3A, Vec2};
use kit_base::geometry::plane::ScreenPlane;
use kit_frame::frame::text::faded;
use kit_frame::frame::{AnchorBox, Band, Draw, FrameBuilder, sprites};

use super::orb;

const QUAD_HALF: Vec2 = Vec2::new(orb::MARK_HALF.x * 1.70, orb::MARK_HALF.y * 1.86);
const ARRIVAL_NS: u64 = 620_000_000;

/// The shield's padded quad in the life orb's art units, scaled to the screen.
#[must_use]
pub fn half_size(units: f32) -> Vec2 {
    QUAD_HALF * units
}

/// Draws the short flare that brings in the Enhanced crest.
pub fn flare(
    builder: &mut FrameBuilder<'_>,
    place: impl Fn(Vec2) -> Affine3A,
    half: Vec2,
    tint: [u8; 4],
    age: u64,
) {
    if builder.reduced_motion() || age >= ARRIVAL_NS {
        return;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "normalized over a fraction of a second"
    )]
    let progress = age as f32 / ARRIVAL_NS as f32;
    let flash = (progress * 9.0 + 0.24).min(1.0) * (1.0 - progress).powi(2);
    let draw = Draw::glow(
        place(half * (0.82 + progress * 0.32)),
        faded(tint, 0.75 * flash),
        sprites::BURST,
        0.0,
    );
    builder.draw_tier_only(Band::Glows, draw);
}

/// Draws the Baseline crest along the same facets as the Enhanced shader.
pub fn outline(
    builder: &mut FrameBuilder<'_>,
    plane: &ScreenPlane,
    centre: Vec2,
    units: f32,
    tint: [u8; 4],
) {
    // Vertices in the padded quad's UV coordinates, as in player_protection.wgsl.
    const OUTLINE: [[f32; 2]; 8] = [
        [0.50, 0.18],
        [0.84, 0.255],
        [0.80, 0.62],
        [0.68, 0.76],
        [0.50, 0.85],
        [0.32, 0.76],
        [0.20, 0.62],
        [0.16, 0.255],
    ];
    let half = half_size(units);
    let points = OUTLINE.map(|point| centre + (Vec2::from(point) * 2.0 - 1.0) * half);
    let width = (2.0 * units).max(1.15);
    let rim = [
        tint[0].midpoint(255),
        tint[1].midpoint(255),
        tint[2].midpoint(255),
        tint[3],
    ];
    for (from, to) in points.into_iter().zip(points.into_iter().cycle().skip(1)) {
        let delta = to - from;
        let centre = (from + to) * 0.5;
        let size = Vec2::new(delta.length() + width, width);
        let unit = plane.layer_transform(
            AnchorBox {
                centre,
                half: Vec2::splat(0.5),
            }
            .rect(),
        );
        let transform = unit
            * Affine3A::from_rotation_z(-delta.to_angle())
            * Affine3A::from_scale(size.extend(1.0));
        builder.draw_tier_only(
            Band::Layer,
            Draw::panel(transform, rim, [0; 4], size, 0.0, 0.0),
        );
    }
}
