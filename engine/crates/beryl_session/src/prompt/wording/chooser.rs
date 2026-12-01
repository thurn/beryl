//! The submit buttons and the chooser for targets in either graveyard.

use super::{NONE, Wording};

/// The button under a prompt that picks, which counts what is picked: "Submit 0"
/// (`0VsYGs88NXA 25:33.5`, `3sEoP_s4DQE 39:01.5`), "Submit 1" (`0VsYGs88NXA 45:18.0`,
/// `IHPV6yRaFlk 50:39.5`), "Submit 2" (`5UHzpVvUkfI 27:36.5`, `WCknTZNbraE 24:09.0`).
pub(super) const SUBMIT: &str = "Submit {picked}";

/// That button with nothing picked, where picking nothing is an answer: "Target up to one
/// nonland permanent you control." (`IHPV6yRaFlk 35:30.0`), "Untap up to two lands."
/// (`gIhJjyoJ0_M 20:07.0`).
pub(in crate::prompt) const SUBMIT_NONE: &str = "Submit 0";

/// The heading, instructions and tabs for targeting across graveyards. The recording shows
/// "Target a creature card." with Reanimate (`WQiYBv23buw 35:54.3`) and "Target a land card."
/// with Deathrite Shaman (`2VW6ZzmS8U4 6:13.7`).
pub(in crate::prompt) const GRAVEYARD_TARGET: Wording = Wording {
    title: "Choose One",
    unnamed: "Choose One",
    subtitle: "Target {what}.",
    ..NONE
};
pub(in crate::prompt) const GRAVEYARD_TABS: [&str; 2] = ["Your Graveyard", "Opponent Graveyard"];

/// An Aura's target instruction (`WQiYBv23buw 32:31.5`).
pub(in crate::prompt) const GRAVEYARD_AURA_TARGET: &str = "Target {what} in a graveyard.";
