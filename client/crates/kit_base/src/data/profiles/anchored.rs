//! Table containers positioned against fixed anchors on the window or its reference stage.

use glam::Vec2;
use serde::Deserialize;

use super::super::tuning::{finite, nonnegative, positive, positive_fraction, vector};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Anchored {
    pub piles: Piles,
    pub shared_piles: SharedPiles,
    pub tray: Tray,
    pub hand: Hand,
    pub opponent_hand: Hand,
    pub stack: Stack,
    /// The gap from the back row to the life orb and step stops, in logical points.
    #[serde(deserialize_with = "nonnegative")]
    pub life_clearance: f32,
    /// The right edge of the floating row, as a fraction of window width.
    #[serde(default = "floating_row_right", deserialize_with = "positive_fraction")]
    pub floating_row_right: f32,
    /// The player anchors in normalized device coordinates, the viewer's first.
    pub players: [Player; 2],
    /// The smallest fraction of its full size a table row shrinks its cards to before they
    /// overlap. A crowded row shrinks only as far as it needs to fit its room with a gap
    /// between neighbours, as Arena's table does.
    #[serde(deserialize_with = "positive_fraction")]
    pub least_row_scale: f32,
    /// How a table of three to six players divides the table into regions; none for a profile
    /// that seats only two.
    #[serde(default)]
    pub grid: Option<Grid>,
}

/// The table of three to six players: each player's region is a rectangle of the camera's
/// required rectangle, two rows of them, the viewer's in the bottom row.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    /// The room between two regions side by side, in millimetres of the table.
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    /// The room the regions keep inside the left and right edges of the camera's required
    /// rectangle, in millimetres of the table.
    #[serde(deserialize_with = "nonnegative")]
    pub margin: f32,
    /// The room the regions of the columns keep free at the table's right, past the right
    /// margin, in millimetres of the table: the column the stack stands in. A region as wide
    /// as the whole grid, as the viewer's in a game of three, reaches the margin, and its rows
    /// end left of the stack as the two-player table's do.
    #[serde(deserialize_with = "nonnegative")]
    pub stack: f32,
    /// How wide the viewer's region is against another region in the bottom row they share
    /// with it: 1.5 makes it half again as wide. With five players it takes two thirds of the row.
    #[serde(deserialize_with = "positive")]
    pub viewer: f32,
    /// How large a region's piles are against the two-player table's, in the regions' corners
    /// beside the life totals and step stops of the narrower regions.
    #[serde(deserialize_with = "positive_fraction")]
    pub pile_scale: f32,
    /// An opponent's card backs along the outer edge of their region.
    pub opponent_hand: GridHand,
}

/// The card backs of an opponent's hand on a table of three to six players.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GridHand {
    /// A card's height on screen, as a fraction of the window's height.
    #[serde(deserialize_with = "positive_fraction")]
    pub height: f32,
    /// The widest the outer cards' centres may stand apart, as a fraction of the region's
    /// width on screen.
    #[serde(deserialize_with = "positive_fraction")]
    pub room: f32,
}

const fn floating_row_right() -> f32 {
    0.35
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
    #[serde(deserialize_with = "vector")]
    pub outer: Vec2,
    #[serde(deserialize_with = "vector")]
    pub middle: Vec2,
    #[serde(deserialize_with = "vector")]
    pub inner: Vec2,
    #[serde(deserialize_with = "positive")]
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SharedPiles {
    /// The middle, upper and lower anchors, in normalized device coordinates.
    #[serde(deserialize_with = "vector")]
    pub centre: Vec2,
    #[serde(deserialize_with = "vector")]
    pub upper: Vec2,
    #[serde(deserialize_with = "vector")]
    pub lower: Vec2,
    #[serde(deserialize_with = "positive")]
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tray {
    #[serde(deserialize_with = "positive")]
    pub stage_height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub y: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    #[serde(deserialize_with = "positive")]
    pub half_most: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub stack_side: f32,
    #[serde(deserialize_with = "positive")]
    pub most: f32,
    #[serde(deserialize_with = "positive")]
    pub least: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub heading: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Hand {
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub step_depth: f32,
    #[serde(deserialize_with = "positive_fraction")]
    pub height: f32,
    #[serde(deserialize_with = "finite")]
    pub edge: f32,
    #[serde(deserialize_with = "positive")]
    pub fan_radius: f32,
    #[serde(deserialize_with = "positive")]
    pub spacing: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub room: f32,
    #[serde(deserialize_with = "finite")]
    pub bias_degrees: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Stack {
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub step_depth: f32,
    #[serde(deserialize_with = "positive_fraction")]
    pub height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub right: f32,
    #[serde(deserialize_with = "finite")]
    pub foot: f32,
    #[serde(deserialize_with = "finite")]
    pub top: f32,
    #[serde(deserialize_with = "positive")]
    pub step: f32,
    #[serde(deserialize_with = "positive")]
    pub reach: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub lean: f32,
    #[serde(deserialize_with = "positive")]
    pub spare: f32,
    #[serde(deserialize_with = "positive_fraction")]
    pub least_scale: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Player {
    #[serde(deserialize_with = "vector")]
    pub life: Vec2,
    #[serde(deserialize_with = "vector")]
    pub pool: Vec2,
}
