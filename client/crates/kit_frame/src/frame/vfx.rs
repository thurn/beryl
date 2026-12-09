//! Procedural Enhanced-tier visual effects (`Material::Vfx`) and shared quad padding geometry.
//!
//! The renderer's procedural VFX shader (`vellum_render::enhanced::vfx`) reads `Vfx` from
//! `Draw::uv[0]` and uses the same padding ratios so outer halos fade out before reaching the
//! quad border.

use glam::{Affine3A, Vec2};
pub use kit_base::data::effect::{HighlightStyle, Vfx};

use super::draw::{Draw, Material, Mesh, TextureArray};

/// Visual palette and motion style for procedural Enhanced lines (`Vfx::LineRibbon` and
/// `Vfx::LineHead`), stored in the low byte of `Draw::uv[3]`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineStyle {
    /// Electric cyan-blue live aiming arrow.
    Aim = 0,
    /// Vivid emerald-green friendly target arrow.
    FriendlyTarget = 1,
    /// Vivid crimson-red hostile target arrow.
    HostileTarget = 2,
    /// Slender rose-crimson confirmed attack beam.
    Attack = 3,
    /// Slender solar-gold confirmed block beam.
    Block = 4,
    /// Faint pale teal-silver connection line linking a source to its derived entry.
    Source = 5,
}

/// The bit of `Draw::uv[3]`, above a line's `LineStyle` byte, that has the line shader draw a
/// target arrow in the colourblind palette's blue or orange (`Palette::COLOURBLIND`) instead of
/// green or red. Must match `LINE_COLOURBLIND` in `line_fx.wgsl`.
pub const LINE_COLOURBLIND: u16 = 1 << 8;
/// The line has a dashed ribbon and a double-chevron head. Must match `LINE_DASHED` in WGSL.
pub const LINE_DASHED: u16 = 1 << 9;
/// Padding around a double-chevron head in units of its stroke half-width. Must match WGSL.
pub const LINE_CHEVRON_PAD: f32 = 3.0;

/// `[side, bottom, top]` quad padding around a chevron (`Vfx::Chevron`, `Vfx::ChevronBlocked`).
pub const CHEVRON_PAD: [f32; 3] = [0.20, 0.05, 0.24];
/// `[side, bottom, top]` quad padding around a blocker's crescent shield (`Vfx::ShieldDome`).
pub const SHIELD_PAD: [f32; 3] = [0.14, 0.06, 0.20];
/// Length-to-width ratio of the faceted spearhead (`Vfx::LineHead`).
pub const LINE_HEAD_ASPECT: f32 = 2.16;
/// `[length_pad, width_pad]` quad padding around a spearhead's half-extents so its outer glow
/// fades cleanly before reaching the quad boundary. Must match `line_fx.wgsl`.
pub const LINE_HEAD_PAD: [f32; 2] = [0.55, 0.95];
/// Quad padding ratio (fraction of base width added to each side) around a highlight shimmer
/// (`Vfx::HighlightShimmer`). Must match `fx/highlight.wgsl`.
pub const HIGHLIGHT_SHIMMER_PAD: f32 = 0.14;
/// Quad padding ratio (fraction of base width added to each side) around a highlight appear pop
/// (`Vfx::HighlightPop`). Must match `fx/highlight.wgsl`.
pub const HIGHLIGHT_POP_PAD: f32 = 0.19;
/// Quad padding ratio around a picked card's burst (`Vfx::SelectBurst`), which throws dust and
/// smoke farther out than the pop. Must match `fx/highlight.wgsl`.
pub const SELECT_BURST_PAD: f32 = 0.32;
/// Quad padding for violet wisps, measured as a share of the subject's width.
pub const VIOLET_WISPS_PAD: f32 = 0.18;
/// Quad padding for dark wisps, measured as a share of the subject's width.
pub const DARK_WISPS_PAD: f32 = 0.30;
/// Padding around a stack copy, in card widths. Matches `fx/stack_copy.wgsl`.
pub const STACK_COPY_PAD: f32 = 0.14;
/// Duration of a picked card's burst, in nanoseconds (1.1 s).
pub const SELECT_BURST_NS: u64 = 1_100_000_000;
/// Duration of the one-shot highlight appear pop, in nanoseconds (400 ms).
pub const HIGHLIGHT_POP_NS: u64 = 400_000_000;

/// Packs start and end ribbon width tapers (each in `(0, 1]`) into one `u16` (`start` in the low
/// byte, `end` in the high byte) for `vs_vfx`.
#[must_use]
pub fn pack_taper(start: f32, end: f32) -> u16 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to [1, 255] first"
    )]
    let byte = |v: f32| (v.clamp(1.0 / 255.0, 1.0) * 255.0).round() as u16;
    byte(start) | (byte(end) << 8)
}

/// Packs start and end mitre slants (each in `[-1, 1]`) into one `u16` (`start` in the low byte,
/// `end` in the high byte) for `vs_vfx`.
#[must_use]
pub fn pack_slant(start: f32, end: f32) -> u16 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to [0, 255] first"
    )]
    let byte = |v: f32| ((v.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u16;
    byte(start) | (byte(end) << 8)
}

fn alpha_byte(opacity: f32) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to [0, 255] first"
    )]
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    alpha
}

impl Draw {
    /// A procedural Enhanced-tier visual effect of `kind` with effect-specific `params`.
    /// For combat shapes (`Vfx::Chevron`, `Vfx::ChevronBlocked`, `Vfx::ShieldDome`), `params`
    /// is `[time_s, fade, seed, aspect]`.
    #[must_use]
    pub fn vfx(transform: Affine3A, tint: [u8; 4], kind: Vfx, params: [f32; 4]) -> Self {
        Self::vfx_styled(transform, tint, kind, 0, params)
    }

    /// A procedural Enhanced-tier visual effect of `kind` and `style` byte (`Draw::uv[3]`)
    /// with effect-specific `params`.
    #[must_use]
    pub fn vfx_styled(
        transform: Affine3A,
        tint: [u8; 4],
        kind: Vfx,
        style: u8,
        params: [f32; 4],
    ) -> Self {
        let mut draw = Self::new(
            transform,
            tint,
            Material::Vfx,
            TextureArray::Atlas,
            Mesh::Quad,
        );
        draw.uv = [kind as u16, 0, 0, u16::from(style)];
        draw.params = params;
        draw
    }

    /// One tapered, mitred segment of a procedural Enhanced-tier luminous line ribbon
    /// (`Vfx::LineRibbon`). `params` is `[time_s, v_start, v_end, length_ratio]`.
    #[must_use]
    pub fn vfx_line_ribbon(
        transform: Affine3A,
        opacity: f32,
        style: LineStyle,
        taper: [f32; 2],
        slant: [f32; 2],
        params: [f32; 4],
    ) -> Self {
        let mut draw = Self::new(
            transform,
            [u8::MAX, u8::MAX, u8::MAX, alpha_byte(opacity)],
            Material::Vfx,
            TextureArray::Atlas,
            Mesh::Quad,
        );
        draw.uv = [
            Vfx::LineRibbon as u16,
            pack_taper(taper[0], taper[1]),
            pack_slant(slant[0], slant[1]),
            u16::from(style as u8),
        ];
        draw.params = params;
        draw
    }

    /// Masks a line ribbon back from `shaft_end`, starting with a gap. `shaft_end` and
    /// `period` are fractions of the whole curve. `gap_share` is a fraction of the period.
    #[must_use]
    pub fn with_line_dashes(mut self, shaft_end: f32, period: f32, gap_share: f32) -> Self {
        debug_assert_eq!(self.uv[0], Vfx::LineRibbon as u16);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the values are clamped to the normalized integer range before casting"
        )]
        let unorm16 = |value: f32| (value.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16;
        self.uv[3] |= LINE_DASHED;
        // The ribbon uses neither an atlas layer nor an RGB tint. The vertex shader reads these
        // fields as the end of the shaft, the dash period, and the share of the period unlit.
        self.layer = unorm16(shaft_end);
        let [lo, hi] = unorm16(period).max(1).to_le_bytes();
        self.tint[..3].copy_from_slice(&[lo, hi, alpha_byte(gap_share).clamp(1, 254)]);
        self
    }

    /// A procedural Enhanced-tier faceted glowing spearhead (`Vfx::LineHead`) seated at the tip
    /// of a luminous line. `params` is `[time_s, fade, seed, aspect]`.
    #[must_use]
    pub fn vfx_line_head(
        transform: Affine3A,
        opacity: f32,
        style: LineStyle,
        params: [f32; 4],
    ) -> Self {
        let mut draw = Self::new(
            transform,
            [u8::MAX, u8::MAX, u8::MAX, alpha_byte(opacity)],
            Material::Vfx,
            TextureArray::Atlas,
            Mesh::Quad,
        );
        draw.uv = [Vfx::LineHead as u16, 0, 0, u16::from(style as u8)];
        draw.params = params;
        draw
    }

    /// A double-chevron head with `[span, back, spacing]` in units of its stroke half-width.
    /// Its transform includes `LINE_CHEVRON_PAD` on every side.
    #[must_use]
    pub fn vfx_line_chevrons(
        transform: Affine3A,
        opacity: f32,
        style: LineStyle,
        [span, back, spacing]: [f32; 3],
    ) -> Self {
        let mut draw = Self::vfx_line_head(transform, opacity, style, [span, 1.0, back, spacing]);
        draw.uv[3] |= LINE_DASHED;
        draw
    }
}

/// Returns `(quad_size, outward_center_offset)` for a procedural shape of `base_width` and
/// `height` with `[side, bottom, top]` padding ratios.
#[must_use]
pub fn padded_quad(base_width: f32, height: f32, [side, bottom, top]: [f32; 3]) -> (Vec2, f32) {
    let width = base_width * (1.0 + 2.0 * side);
    let quad_height = height + (bottom + top) * base_width;
    let center = f32::midpoint(height, (top - bottom) * base_width);
    (Vec2::new(width, quad_height), center)
}

/// Period over which continuous ambient VFX clocks wrap, in nanoseconds (1000 seconds),
/// keeping `f32` phase precision crisp across long games.
const LOOP_WRAP_NS: u64 = 1_000_000_000_000;

/// Converts a nanosecond frame clock into a wrapped looping time in seconds (`[0, 1000)`).
#[must_use]
pub fn loop_time_s(now: u64) -> f32 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "wrapped to 1000 seconds so f32 retains sub-millisecond precision"
    )]
    let time_s = (now % LOOP_WRAP_NS) as f32 / 1e9;
    time_s
}

/// The tint of a Baseline highlight, including when its entrance began and its phase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighlightTint {
    pub base: [u8; 4],
    pub began: u64,
    pub seed: f32,
}

impl HighlightTint {
    /// Samples the highlight at the table's clock time, in nanoseconds.
    #[must_use]
    pub fn at(self, now: u64) -> [u8; 4] {
        baseline_highlight_tint(self.base, now, now.saturating_sub(self.began), self.seed)
    }

    /// Samples the tint of one shadow in the outline at its share of the full opacity.
    #[must_use]
    pub fn shadow_at(self, now: u64, opacity: u8) -> [u8; 4] {
        let mut tint = self.at(now);
        tint[3] = shadow_opacity(tint[3], opacity);
        tint
    }
}

/// Scales an outline's opacity for one of its shadows.
#[must_use]
pub fn shadow_opacity(alpha: u8, opacity: u8) -> u8 {
    u8::try_from(u16::from(alpha) * u16::from(opacity) / 255).expect("the product is at most 255")
}

/// A draw record whose tint changes with the clock while its geometry is at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TintedDraw {
    pub(super) index: u32,
    pub(super) tint: HighlightTint,
    pub(super) opacity: u8,
}

/// Computes a cheap Baseline-tier animated tint for an outline highlight: a slow 3.5 s shimmer
/// plus a brief 400 ms brightness lift when the highlight first appears.
#[must_use]
pub fn baseline_highlight_tint(tint: [u8; 4], now: u64, age_ns: u64, seed: f32) -> [u8; 4] {
    let time_s = loop_time_s(now);
    let wave =
        0.5 + 0.5 * (time_s * (std::f32::consts::TAU / 3.5) + seed * std::f32::consts::TAU).sin();
    let pop = if age_ns < HIGHLIGHT_POP_NS {
        #[expect(
            clippy::cast_precision_loss,
            reason = "age_ns is strictly below 400_000_000 ns"
        )]
        let u = 1.0 - age_ns as f32 / HIGHLIGHT_POP_NS as f32;
        u * u
    } else {
        0.0
    };
    let lift = 0.14 * wave + 0.30 * pop;
    let alpha_scale = (0.90 + 0.10 * wave + 0.08 * pop).min(1.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to [0, 255] before casting"
    )]
    let lift_channel = |channel: u8, target: f32| -> u8 {
        let c = f32::from(channel);
        (c + (target - c) * lift).clamp(0.0, 255.0).round() as u8
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to [0, 255] before casting"
    )]
    let alpha = (f32::from(tint[3]) * alpha_scale).clamp(0.0, 255.0).round() as u8;
    [
        lift_channel(tint[0], 195.0),
        lift_channel(tint[1], 255.0),
        lift_channel(tint[2], 242.0),
        alpha,
    ]
}
