//! Geometry shared by trays in both kinds of table layout.

use glam::Vec2;
use serde::Deserialize;

use super::super::tuning::{nonnegative, positive, vector};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TrayTuning {
    /// Millimetres in front of the camera for the first card.
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
    pub fan: Fan,
    /// A scry's one row, a card back among its cards, measured on Arena's scry
    /// (`SN9QFe2kM4Y 29:18.5`): each card starts about half a card's width after the one
    /// before it, and the row's ends are turned about four degrees.
    pub scry: Fan,
    pub put_back: PutBack,
    /// The slider under a fan that scrolls, or None for a layout that draws none: a phone has
    /// no room for it between the fan and the prompt's question, and a finger drags the fan.
    pub slider: Option<Slider>,
}

/// The slider under a tray fan that scrolls, which Arena draws under its search browser
/// (`0VsYGs88NXA 26:50`, `46:20`, `3yHFc9e6JEM 14:59`): a thin line, centred under the fan, with
/// a pill on it that shows two arrows and stands where the fan is scrolled to. The line's length
/// is a fraction of the width of the region the fan is seen through, and the other lengths
/// fractions of the window's height, as Arena's interface scales with it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Slider {
    /// How long the line is, as a fraction of the fan's width: Arena's is 0.4 of its fan.
    #[serde(deserialize_with = "positive")]
    pub track: f32,
    /// How thick the line is.
    #[serde(deserialize_with = "positive")]
    pub line: f32,
    /// How wide and how tall the pill is.
    #[serde(deserialize_with = "vector")]
    pub thumb: Vec2,
    /// How far below the fan's lowest card the top of the pill lies. The fan's region reaches
    /// further below its cards on some prompts than others, so the pill is placed from the
    /// cards: Arena's stands about 0.036 of the window's height under its fan's end cards.
    #[serde(deserialize_with = "positive")]
    pub below: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fan {
    #[serde(deserialize_with = "nonnegative")]
    pub step: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub turn: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub drop: f32,
    /// How much of each card scrolled past an end of a fan shows beside the card over it, as a
    /// fraction of a card's width: Arena's search browser stacks those cards at its ends.
    #[serde(deserialize_with = "nonnegative")]
    pub peek: f32,
    /// How many of the cards stacked at an end show their edge; the rest lie under them.
    pub stacked: u8,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PutBack {
    #[serde(deserialize_with = "nonnegative")]
    pub cascade: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub between: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub step: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub least_step: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub turn: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub drop: f32,
    #[serde(deserialize_with = "vector")]
    pub column_turns: Vec2,
    #[serde(deserialize_with = "nonnegative")]
    pub pile_rise: f32,
    pub deck_backs: usize,
    #[serde(deserialize_with = "vector")]
    pub deck_offset: Vec2,
}

impl PutBack {
    /// How many `deck_offset` steps the back `index` of the `deck_backs` lies from the front
    /// one, the deepest first: it also lies that many millimetres further from the eye.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "a deck is drawn with a few backs"
    )]
    pub fn steps_under(&self, index: usize) -> f32 {
        self.deck_backs.saturating_sub(1 + index) as f32
    }

    /// How far above the front back the deepest one reaches, in stage pixels: the edge of the
    /// deck the backs draw, which a heading over it must clear.
    #[must_use]
    pub fn backs_edge(&self) -> f32 {
        (-self.deck_offset.y * self.steps_under(0)).max(0.0)
    }
}
