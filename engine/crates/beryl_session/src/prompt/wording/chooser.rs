//! The submit buttons and the chooser for targets in either graveyard.

use super::{NONE, Worded, Wording, seen};

/// The button under a prompt that picks, which counts what is picked: "Submit 0", "Submit 1",
/// "Submit 2".
pub(super) const SUBMIT: Worded = seen(
    "Submit {picked}",
    &[
        "0VsYGs88NXA 25:33.5",
        "3sEoP_s4DQE 39:01.5",
        "0VsYGs88NXA 45:18.0",
        "5UHzpVvUkfI 27:36.5",
    ],
);

/// That button with nothing picked, where picking nothing is an answer: "Target up to one
/// nonland permanent you control.", "Untap up to two lands.".
pub(in crate::prompt) const SUBMIT_NONE: Worded =
    seen("Submit 0", &["IHPV6yRaFlk 35:30.0", "gIhJjyoJ0_M 20:07.0"]);

/// Where the recordings show targeting across graveyards: "Target a creature card." with
/// Reanimate and "Target a land card." with Deathrite Shaman.
const ACROSS: &[&str] = &["WQiYBv23buw 35:54.3", "2VW6ZzmS8U4 6:13.7"];

/// The heading and instructions for targeting across graveyards.
pub(in crate::prompt) const GRAVEYARD_TARGET: Wording = Wording {
    title: seen("Choose One", ACROSS),
    unnamed: seen("Choose One", ACROSS),
    subtitle: seen("Target {what}.", ACROSS),
    ..NONE
};

/// The tabs of that chooser, the viewer's graveyard and then the opponent's.
pub(in crate::prompt) const GRAVEYARD_TABS: [Worded; 2] = [
    seen(
        "Your Graveyard",
        &["WQiYBv23buw 35:54.5", "2VW6ZzmS8U4 6:14.0"],
    ),
    seen(
        "Opponent Graveyard",
        &["WQiYBv23buw 35:54.5", "2VW6ZzmS8U4 6:14.0"],
    ),
];

/// An Aura's target instruction.
pub(in crate::prompt) const GRAVEYARD_AURA_TARGET: Worded =
    seen("Target {what} in a graveyard.", &["WQiYBv23buw 32:31.5"]);
