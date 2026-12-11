//! Container dimensions for a table divided into horizontal bands.

use glam::Vec3;
use serde::{Deserialize, Deserializer};

use super::super::tuning::{finite, nonnegative, positive, positive_fraction, vector};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Banded {
    pub piles: Piles,
    pub shared_piles: SharedPiles,
    pub stack: Stack,
    pub hand: Hand,
    pub opponent_hand: OpponentHand,
    pub tray: Tray,
    #[serde(deserialize_with = "nonnegative")]
    pub dock_gap: f32,
    #[serde(deserialize_with = "positive")]
    pub button_height: f32,
    /// The resource pool's offset from the adjacent score, in logical points.
    #[serde(default, deserialize_with = "vector")]
    pub pool_offset: glam::Vec2,
    /// The point of the pool's own box that stands at `pool_offset`, as fractions of its
    /// width and height: `[0, 0]` is its top left corner, `[1, 0.5]` the middle of its
    /// right edge.
    #[serde(default, deserialize_with = "vector")]
    pub pool_align: glam::Vec2,
    /// Maximum width of a floating resource pool before wrapping, in logical points.
    #[serde(default)]
    pub pool_width: Option<f32>,
    /// How the rows scale. With no tuning they overlap and scroll at full size.
    #[serde(default)]
    pub rows: Option<Rows>,
    /// The minimum distance from the top safe inset to the centre of the top score.
    #[serde(default, deserialize_with = "nonnegative")]
    pub opponent_life_below_safe: f32,
    /// Width reserved for controls to the right of the back rows, in logical points.
    #[serde(default, deserialize_with = "nonnegative")]
    pub dock_room: f32,
    /// Whether the back rows start to the right of the adjacent piles.
    #[serde(default)]
    pub rows_clear_piles: bool,
    /// Width reserved for controls to the left of the middle rows, in logical points.
    #[serde(default, deserialize_with = "nonnegative")]
    pub phase_room: f32,
}

/// Where the phone pager's opponent badges stand in the opponent's strip: one badge for each
/// opponent, in turn order, from `left` points right of the safe area's left edge, each at most
/// `width` points wide and `height` tall, `gap` points apart, all clear of the last `right`
/// points of the column, where the menu stands. A badge keeps the last `foot` points of its
/// height for the counts along its foot, under its life total.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BadgeStrip {
    #[serde(deserialize_with = "nonnegative")]
    pub left: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub right: f32,
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub foot: f32,
}

/// Scale and overflow tuning for the horizontal rows.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rows {
    /// The minimum item width in the main rows, in logical points.
    #[serde(deserialize_with = "positive")]
    pub least_width: f32,
    /// Minimum scale of the outer rows, as a fraction of full size.
    #[serde(deserialize_with = "positive_fraction")]
    pub outer_least: f32,
    /// Optional minimum height of the outer items, in logical points.
    #[serde(default)]
    pub outer_least_height: Option<f32>,
    /// Maximum width of the outer items, in logical points.
    #[serde(deserialize_with = "positive")]
    pub outer_width: f32,
    /// Preferred extension of the camera region for each outer row, in millimetres.
    #[serde(deserialize_with = "nonnegative")]
    pub outer_room: f32,
    /// Whether a row whose cards do not fit at its least size collapses into one pile, which a
    /// press opens in the viewer, instead of overlapping its cards and scrolling. Every card a
    /// finger presses then keeps its touch target (`client/AGENTS.md`, "Sizes on a phone").
    #[serde(default)]
    pub collapse: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Piles {
    pub you: Pile,
    pub opponent: Pile,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pile {
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    /// The centres of the three pile slots from the left edge of the safe area.
    #[serde(deserialize_with = "centres")]
    pub x: Vec3,
    /// The minimum distance below the top safe inset.
    #[serde(default, deserialize_with = "nonnegative")]
    pub below_safe: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SharedPiles {
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    /// Horizontal centre of the pile column from the left safe inset, in logical points.
    #[serde(deserialize_with = "positive")]
    pub left: f32,
    /// The space between two piles of the column, in logical points.
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    /// Vertical offset from the seam between the two middle rows, in logical points.
    #[serde(default, deserialize_with = "finite")]
    pub y_offset: f32,
}

fn centres<'de, D: Deserializer<'de>>(de: D) -> Result<Vec3, D::Error> {
    <[f32; 3]>::deserialize(de).map(Vec3::from_array)
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Stack {
    /// Width of the right-hand column, in logical points, or 0 to use the whole middle band.
    #[serde(default, deserialize_with = "nonnegative")]
    pub side_width: f32,
    /// Space reserved to the right of the column, in logical points.
    #[serde(default, deserialize_with = "nonnegative")]
    pub side_right: f32,
    /// Whether rows reserve horizontal space for the column.
    #[serde(default)]
    pub reserved: bool,
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    #[serde(deserialize_with = "positive")]
    pub step: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub count_room: f32,
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub step_depth: f32,
    /// How much room to reserve at each end of the column, in logical points.
    #[serde(default, deserialize_with = "nonnegative")]
    pub ends: f32,
    /// How much room to reserve at each end in the shared-pile layout.
    #[serde(default, deserialize_with = "nonnegative")]
    pub shared_ends: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Hand {
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub step_depth: f32,
    #[serde(deserialize_with = "positive")]
    pub fan_radius: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "finite")]
    pub bias_degrees: f32,
    /// Whether back rows start to the right of the adjacent piles and controls.
    #[serde(default)]
    pub clear_piles: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OpponentHand {
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    #[serde(deserialize_with = "positive")]
    pub step: f32,
    #[serde(deserialize_with = "finite")]
    pub rise: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub right: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub room: f32,
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub step_depth: f32,
    #[serde(deserialize_with = "positive")]
    pub fan_radius: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tray {
    #[serde(deserialize_with = "nonnegative")]
    pub inset: f32,
    #[serde(deserialize_with = "positive")]
    pub most: f32,
    #[serde(deserialize_with = "positive")]
    pub least: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub heading: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub least_step: f32,
    /// Whether the prompt's buttons stand at the right of the viewer's strip, beside the
    /// tray's second pile rather than under it: the second pile then reaches down to the top
    /// of the viewer's strip, and the tray keeps `Banded::dock_room` free at its right.
    #[serde(default)]
    pub beside_dock: bool,
}
