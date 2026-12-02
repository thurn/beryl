//! Shared flat-layer, story gallery and manual-table tuning.

use serde::Deserialize;

use super::tuning::{fraction, nonnegative, positive, positive_fraction};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Flat {
    #[serde(deserialize_with = "nonnegative")]
    pub transition_ms: f32,
    pub browser_motion_ms: u32,
    /// How long a chooser face takes to grow or shrink when the pointer moves.
    #[serde(default, deserialize_with = "nonnegative")]
    pub way_hover_ms: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub menu_edge: f32,
    pub tooltip: Tooltip,
    pub manual: Manual,
    pub gallery: Gallery,
    pub badge: Badge,
}

/// The badge of a player designation such as the monarch (`game_hud::hud::badges`).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Badge {
    /// How long the badge takes to glide to the other player's half when its holder changes.
    #[serde(deserialize_with = "nonnegative")]
    pub glide_ms: f32,
    /// How long a badge that appears where there was none takes to grow in and fade in.
    #[serde(deserialize_with = "nonnegative")]
    pub appear_ms: f32,
    /// The scale an appearing badge grows from.
    #[serde(deserialize_with = "positive_fraction")]
    pub appear_scale: f32,
    /// The height of the crown, as a share of the badge's.
    #[serde(deserialize_with = "positive_fraction")]
    pub crown: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tooltip {
    pub delay_ms: u32,
    #[serde(deserialize_with = "nonnegative")]
    pub fade_ms: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Gallery {
    #[serde(deserialize_with = "positive")]
    pub catalog_width: f32,
    #[serde(deserialize_with = "fraction")]
    pub stacked_catalog_share: f32,
    #[serde(deserialize_with = "positive")]
    pub row_height: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manual {
    #[serde(deserialize_with = "nonnegative")]
    pub edge: f32,
    pub palette: Palette,
    pub log: ManualLog,
    pub drop: DropTarget,
    pub link: LinkBanner,
    #[serde(deserialize_with = "nonnegative")]
    pub sweep_rim: f32,
    pub selection: Selection,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub top: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManualLog {
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DropTarget {
    #[serde(deserialize_with = "fraction")]
    pub opponent_hand: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub rim: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LinkBanner {
    #[serde(deserialize_with = "nonnegative")]
    pub top: f32,
    #[serde(deserialize_with = "fraction")]
    pub top_share: f32,
    #[serde(deserialize_with = "positive")]
    pub width: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    #[serde(deserialize_with = "nonnegative")]
    pub above: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_y: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_x: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub radius: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub rim: f32,
}

impl Flat {
    /// The bundled tuning for standalone toolkit callers.
    #[must_use]
    pub fn shipped() -> Self {
        super::tuning::read(
            "flat.json",
            include_str!("../../../../../data/client/flat.json"),
        )
        .expect("bundled flat-layer tuning")
    }
}

impl Tooltip {
    /// The wait before a resting pointer reveals a tooltip, on the frame clock.
    #[must_use]
    pub const fn delay_ns(self) -> u64 {
        self.delay_ms as u64 * 1_000_000
    }
}
