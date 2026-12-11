//! Shared presentation tuning for the game HUD.

use serde::Deserialize;

use super::tuning::{fraction, nonnegative, positive, positive_fraction};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Hud {
    pub steps: StepTrack,
    pub incoming: IncomingStyle,
    pub opening: OpeningStyle,
    pub thinking: ThinkingStyle,
    pub avatar_glow: AvatarGlow,
    pub result_banner: ResultBanner,
    pub banner_ms: u32,
    #[serde(deserialize_with = "nonnegative")]
    pub banner_gap: f32,
}

/// The flare and emblem behind the result's title (`hud.json`'s `result_banner`).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ResultBanner {
    /// The banner's width as a share of the window's width.
    #[serde(deserialize_with = "positive_fraction")]
    pub width: f32,
    /// Its height as a share of its width. Must match what `fx/result.wgsl` expects: the
    /// emblem's spikes and point reach 0.17 of the width over and under the middle at this
    /// aspect.
    #[serde(deserialize_with = "positive")]
    pub aspect: f32,
    /// The Baseline burst: how long it takes to open across the banner, in seconds, when it
    /// starts to fade and how long the fade takes (the Enhanced shader's own timeline is the
    /// same), its height as a share of the banner's width, and its opacity.
    #[serde(deserialize_with = "positive")]
    pub burst_open_s: f32,
    #[serde(deserialize_with = "positive")]
    pub burst_fade_from_s: f32,
    #[serde(deserialize_with = "positive")]
    pub burst_fade_s: f32,
    #[serde(deserialize_with = "positive_fraction")]
    pub burst_height: f32,
    #[serde(deserialize_with = "positive_fraction")]
    pub burst_opacity: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ThinkingStyle {
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    /// How long the spinner takes to turn once.
    #[serde(deserialize_with = "positive")]
    pub turn_ms: f32,
}

/// The glows on a player's life orb (`hud.json`'s `avatar_glow`), after MTG Arena's avatar
/// frame: the active player's turn glow, the heat on its rim during combat (where Arena grows
/// spikes, UI Conventions exception 10), and the rays behind the orb of the player who must
/// decide (`UrGalw_f35w` at 19:24.5, 19:57.5 and 20:53.5).
/// Sizes are in the orb art's units, which the layout's `orb_scale` scales.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AvatarGlow {
    /// The width and height of the turn glow's quad, centred on the orb's face. Must match
    /// `TURN_CORE` in `fx/avatar.wgsl`: the core's half size there is 49 and 37 units over these.
    pub turn_size: [f32; 2],
    /// The width and height of the decision glow's quad.
    pub decision_size: [f32; 2],
    /// How far above the orb's face the decision glow's quad is centred.
    pub decision_rise: f32,
    /// The viewer's turn glow (Arena's orange) and the opponent's (Arena's blue).
    pub turn_tints: [[u8; 4]; 2],
    /// The decision glow's pale gold.
    pub decision_tint: [u8; 4],
    /// How long a glow takes to come up, and to go.
    #[serde(deserialize_with = "positive")]
    pub fade_in_ms: f32,
    #[serde(deserialize_with = "positive")]
    pub fade_out_ms: f32,
    /// The width of the Baseline tier's decision glow, a burst of rays behind the orb, as a
    /// multiple of the core's width.
    #[serde(deserialize_with = "positive")]
    pub burst_size: f32,
    /// The Baseline burst's opacity.
    #[serde(deserialize_with = "fraction")]
    pub burst_opacity: f32,
    /// The orb of the player who lost the game goes dark as their defeat burst plays, and
    /// stays dark (Arena's avatar and life total go dark under the burst, `XQi0k3X_Zu0`
    /// 15:09.5 to 15:10.0): it begins to darken this long into the game-ending dwell,
    #[serde(deserialize_with = "nonnegative")]
    pub defeat_delay_ms: f32,
    /// takes this long to go dark,
    #[serde(deserialize_with = "positive")]
    pub defeat_dim_ms: f32,
    /// is covered then by a disc of this color over its core and bezel,
    pub defeat_tint: [u8; 4],
    /// and keeps this share of its life total's opacity.
    #[serde(deserialize_with = "fraction")]
    pub defeat_total_opacity: f32,
}

impl ThinkingStyle {
    /// One full turn of the thinking spinner, in nanoseconds.
    #[must_use]
    pub const fn turn_ns(self) -> f32 {
        self.turn_ms * 1_000_000.0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StepTrack {
    #[serde(deserialize_with = "fraction")]
    pub off: f32,
    #[serde(deserialize_with = "fraction")]
    pub fixed: f32,
    /// How long a phase icon takes to brighten or dim on hover.
    #[serde(deserialize_with = "nonnegative")]
    pub hover_ms: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct IncomingStyle {
    #[serde(deserialize_with = "positive")]
    pub line: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub lethal_glow_blur: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OpeningStyle {
    #[serde(deserialize_with = "nonnegative")]
    pub waiting_gap: f32,
    #[serde(deserialize_with = "positive")]
    pub waiting_height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub choice_gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub choice_top: f32,
    #[serde(deserialize_with = "positive")]
    pub dot: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub dot_gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub dot_inset: f32,
    /// How far the heading stands lower, in stage points, while the opponent-thinking
    /// indicator shows under the opponent's life orb, so that the heading's text clears it.
    #[serde(deserialize_with = "nonnegative")]
    pub thinking_clearance: f32,
}

impl Hud {
    /// The time a combat banner stays visible, on the frame clock.
    #[must_use]
    pub const fn banner_ns(self) -> u64 {
        self.banner_ms as u64 * 1_000_000
    }
}
