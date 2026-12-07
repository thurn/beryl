//! The sizes of object badges, from
//! `data/client/badges.json`. Lengths are in the web card's em, a share of a table card's
//! width (`em`), unless a field says otherwise. Sizes in points are the sizes text is shaped at,
//! so a change to one reshapes the badges' text.

use serde::Deserialize;

use super::tuning::{fraction, nonnegative, positive, positive_fraction, read};

/// Every badge's sizes.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BadgeTuning {
    /// The web card's em, as a share of a table card's width.
    #[serde(deserialize_with = "positive")]
    pub em: f32,
    /// How far a badge's panel lies above the card's face; its text lies twice as far.
    #[serde(deserialize_with = "nonnegative")]
    pub raise: f32,
    /// The size in points every badge's numbers and named counters' names are shaped at.
    #[serde(deserialize_with = "positive")]
    pub numeral_points: f32,
    pub plaque: Plaque,
    pub counter: CounterBadge,
    pub disc: CounterDisc,
    #[serde(default)]
    pub progress: ProgressBadge,
    pub lock: LockBadge,
    pub count: CountBadge,
    pub note: NoteTag,
    pub copy: CopyTag,
}

impl BadgeTuning {
    /// Reads `badges.json`'s text.
    ///
    /// # Errors
    ///
    /// Returns the key at fault if the text is not valid badge tuning.
    pub fn parse(text: &str) -> Result<Self, String> {
        read("badges.json", text)
    }
}

/// The plaque of power and toughness, or loyalty, at the card's bottom right.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plaque {
    #[serde(deserialize_with = "nonnegative")]
    pub right: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub bottom: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub min_width: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub radius: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub border: f32,
    #[serde(deserialize_with = "positive")]
    pub numerals: f32,
    /// Thickness of the colourblind raised/lowered bar, as a share of the numeral height.
    #[serde(deserialize_with = "positive_fraction")]
    pub bar_thickness: f32,
    /// Gap between a number's glyphs and its colourblind bar, as a share of the numeral height.
    #[serde(deserialize_with = "nonnegative")]
    pub bar_gap: f32,
}

/// The named counters' rows above the plaque, and the foot line a copy's label sits on.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CounterBadge {
    #[serde(deserialize_with = "nonnegative")]
    pub left: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub bottom: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub radius: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub border: f32,
    #[serde(deserialize_with = "positive")]
    pub numerals: f32,
    #[serde(deserialize_with = "positive")]
    pub name: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub name_gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub named_bottom: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub named_right: f32,
}

/// A counter's disc, one for each kind of counter, standing down the card's right edge from
/// just below its name bar, as Arena shows a counter on a permanent. `top` is the distance from
/// the card's top edge to the first disc's top, and `overhang` how far a disc passes the card's
/// right edge. A count too wide for a disc of `size` stretches it into a pill.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CounterDisc {
    #[serde(deserialize_with = "nonnegative")]
    pub top: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub overhang: f32,
    #[serde(deserialize_with = "positive")]
    pub size: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub border: f32,
    #[serde(deserialize_with = "positive")]
    pub numerals: f32,
}

/// A column of badges on the face of a card, with a size limit as the column fills.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ProgressBadge {
    #[serde(deserialize_with = "nonnegative")]
    pub left: f32,
    /// The center of the first badge above mid-card, as a share of the half-height.
    #[serde(deserialize_with = "fraction")]
    pub first: f32,
    /// The distance between the first and last badge centers, as a share of the half-height.
    #[serde(deserialize_with = "positive_fraction")]
    pub span: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    /// The maximum share of a step between badges that one badge can occupy.
    #[serde(deserialize_with = "positive_fraction")]
    pub max_fill: f32,
    /// The height of the text as a share of the badge height.
    #[serde(deserialize_with = "positive_fraction")]
    pub numeral_scale: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding: f32,
}

impl Default for ProgressBadge {
    fn default() -> Self {
        Self {
            left: 0.4,
            first: 0.25,
            span: 0.76,
            height: 1.6,
            max_fill: 0.95,
            numeral_scale: 0.95,
            padding: 0.2,
        }
    }
}

/// The lock of a permanent that doesn't untap, in the card's top left corner.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LockBadge {
    #[serde(deserialize_with = "nonnegative")]
    pub left: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub top: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    #[serde(deserialize_with = "positive")]
    pub icon: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_left: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_right: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub radius: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub border: f32,
}

/// How many identical permanents a pile holds, at the card's top right.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CountBadge {
    #[serde(deserialize_with = "nonnegative")]
    pub right: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub top: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub radius: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub border: f32,
    #[serde(deserialize_with = "positive")]
    pub numerals: f32,
}

/// A permanent's note or chosen value, a line across the top of its face.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NoteTag {
    #[serde(deserialize_with = "nonnegative")]
    pub top: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub side: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_x: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_y: f32,
    #[serde(deserialize_with = "positive")]
    pub text: f32,
    #[serde(deserialize_with = "positive")]
    pub line_height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub radius: f32,
    #[serde(deserialize_with = "positive")]
    pub points: f32,
}

/// A copy's label, at the left of its foot.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CopyTag {
    #[serde(deserialize_with = "nonnegative")]
    pub padding_x: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_y: f32,
    #[serde(deserialize_with = "positive")]
    pub text: f32,
    #[serde(deserialize_with = "positive")]
    pub line_height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub radius: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub border: f32,
    #[serde(deserialize_with = "positive")]
    pub points: f32,
}
