//! The colours that tell the player a state: the light of each kind of arrow or line, and the
//! outline or symbol a prompt puts on what may be picked. Code that draws one of these states
//! reads it from the palette in use (`FrameBuilder::palette`), so the Colourblind indicators
//! setting can swap every one of them at once.
//!
//! Each colour is RGBA, not premultiplied. The Enhanced tier's line shader keeps its own tones
//! for the same arrows (`line_palette` in `vellum_render/src/enhanced/line_fx.wgsl`), chosen to
//! match the hues here.

use crate::tokens::color;

/// One set of state colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// The light of a live aiming arrow: Arena's electric cyan.
    pub aim_line: [u8; 4],
    /// The light of an arrow at a target its chooser controls.
    pub friendly_target: [u8; 4],
    /// The light of an arrow at a target its chooser does not control.
    pub hostile_target: [u8; 4],
    /// The light of a confirmed attack line: rose-crimson.
    pub attack_line: [u8; 4],
    /// The light of a block line: solar gold.
    pub block_line: [u8; 4],
    /// The light of the line from an ability to its source: pale teal-silver.
    pub source_line: [u8; 4],
    /// The hot core of each of those six, which lights the middle of its ribbon.
    pub aim_line_core: [u8; 4],
    pub friendly_target_core: [u8; 4],
    pub hostile_target_core: [u8; 4],
    pub attack_line_core: [u8; 4],
    pub block_line_core: [u8; 4],
    pub source_line_core: [u8; 4],
    /// The outline of what may be picked, which is also the outline of a card you can play: the
    /// `--tone` of `.stage-mark-eligible` in `ui/src/stage/stage.css`.
    pub mark_eligible: [u8; 4],
    /// The hover highlight: the eligible cyan shifted toward blue.
    pub mark_hover: [u8; 4],
    /// The outline of what has been picked: the `--tone` of `.stage-mark-selected`.
    pub mark_selected: [u8; 4],
    /// The ring round what the offered default would use: the border of
    /// `.stage-mark-suggested`, the `--ember` token.
    pub mark_suggested: [u8; 4],
    /// The tap symbol on a permanent picked to pay a cost: the `color` of
    /// `.stage-mark-paying::after`.
    pub mark_paying: [u8; 4],
    /// The outline of a target its chooser controls: the `--tone` of
    /// `.stage-mark-friendly-target`.
    pub mark_friendly_target: [u8; 4],
    /// The outline of a target its chooser does not control: the `--tone` of
    /// `.stage-mark-hostile-target`.
    pub mark_hostile_target: [u8; 4],
}

impl Palette {
    /// The palette with Colourblind indicators off: green at a friendly target and red at a
    /// hostile one (UI Conventions, exception 4), the rest matching Arena.
    pub const DEFAULT: Self = Self {
        aim_line: [20, 194, 255, 255],
        friendly_target: [20, 235, 128, 255],
        hostile_target: [255, 43, 26, 255],
        attack_line: [235, 58, 78, 255],
        block_line: [255, 168, 26, 255],
        source_line: [136, 208, 192, 255],
        aim_line_core: [220, 252, 255, 255],
        friendly_target_core: [219, 255, 230, 255],
        hostile_target_core: [255, 219, 179, 255],
        attack_line_core: [255, 224, 230, 255],
        block_line_core: [255, 247, 204, 255],
        source_line_core: [224, 248, 242, 255],
        mark_eligible: [51, 220, 254, 255],
        mark_hover: [90, 175, 255, 255],
        mark_selected: [255, 205, 96, 255],
        mark_suggested: color::EMBER,
        mark_paying: [243, 234, 215, 255],
        mark_friendly_target: [116, 240, 136, 255],
        mark_hostile_target: [255, 92, 74, 255],
    };

    /// The palette with Colourblind indicators on: blue where the default has green and
    /// orange where it has red, after the Okabe-Ito blue `#0072B2` and orange `#E69F00`. The
    /// blue is deeper and the orange redder than those, so that the blue stays clear of the
    /// eligible cyan and the orange outline of the picked gold under simulated protanopia,
    /// deuteranopia and tritanopia. No other state shares the eligible cyan, the outline of a
    /// card you can play.
    pub const COLOURBLIND: Self = Self {
        friendly_target: [20, 100, 220, 255],
        hostile_target: [235, 105, 0, 255],
        friendly_target_core: [210, 228, 255, 255],
        hostile_target_core: [255, 226, 190, 255],
        mark_friendly_target: [40, 110, 230, 255],
        mark_hostile_target: [225, 85, 0, 255],
        ..Self::DEFAULT
    };

    /// The palette in use when Colourblind indicators is `colourblind`.
    #[must_use]
    pub const fn of(colourblind: bool) -> &'static Self {
        if colourblind {
            &Self::COLOURBLIND
        } else {
            &Self::DEFAULT
        }
    }
}
