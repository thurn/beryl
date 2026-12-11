//! The display of notices and cards presented above the table.

use glam::Vec2;
use serde::Deserialize;

use super::tuning::{finite, fraction, nonnegative, positive, vector};

/// The time shares over which a notice fades in and out.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FadeShares {
    #[serde(deserialize_with = "fraction")]
    pub r#in: f32,
    #[serde(deserialize_with = "fraction")]
    pub out: f32,
}

/// Fade timing for each kind of notice.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Notices {
    pub turn: FadeShares,
    pub pill: FadeShares,
    pub banner: FadeShares,
}

/// The revealed cards fan, its desktop position and the pill that opens it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Revealed {
    #[serde(deserialize_with = "vector")]
    pub at: Vec2,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub step: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub reach: f32,
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
    #[serde(deserialize_with = "finite")]
    pub pill_x: f32,
    #[serde(deserialize_with = "finite")]
    pub pill_y: f32,
}

/// The distance in front of the camera of a card shown over the flat layer.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Shown {
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
    pub opening: Opening,
    pub jolt: Jolt,
}

/// How far a shake of the picture jolts each item of a fan: away from the fan's middle, down
/// its own height toward the fan's foot, more near the middle, and tilted away from the middle.
/// Each range is drawn from at random for each item and each shake.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Jolt {
    /// The least and the most an item moves away from the middle, in item widths.
    pub lateral: [f32; 2],
    /// How far every item drops, in item heights.
    #[serde(deserialize_with = "nonnegative")]
    pub drop: f32,
    /// How much further an item at the very middle drops, in item heights, falling to nothing
    /// at `reach` from the middle.
    #[serde(deserialize_with = "nonnegative")]
    pub drop_middle: f32,
    /// How far from the middle the extra drop reaches, in item widths.
    #[serde(deserialize_with = "positive")]
    pub reach: f32,
    /// The least and the most an item tilts, in degrees.
    pub roll_degrees: [f32; 2],
    /// How near the middle an item must stand, in item widths, to go either way at random.
    #[serde(deserialize_with = "nonnegative")]
    pub middle: f32,
}

/// Durations for revealing, keeping and rearranging the opening hand.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    #[serde(deserialize_with = "nonnegative")]
    pub flip_ms: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub kept_ms: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub cross_ms: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub shift_ms: f32,
    /// How long a mulligan's hand takes to drop from the opening to the screen's foot: Arena's
    /// is gone from its fan within 0.13 to 0.17 seconds of the click (`kQSea5k5YQs 27:40.63` to
    /// `27:40.80`, `f3lG55afpgI 9:32.85` to `9:33.00`).
    #[serde(deserialize_with = "nonnegative")]
    pub away_ms: f32,
    /// How long the hand dealt after a mulligan takes to rise from the screen's foot into its
    /// fan: Arena's spreads from a pile at the foot to the fan in 0.2 to 0.27 seconds
    /// (`kQSea5k5YQs 27:40.83` to `27:41.07`, `f3lG55afpgI 9:33.15` to `9:33.35`).
    #[serde(deserialize_with = "nonnegative")]
    pub dealt_ms: f32,
}
