//! The submit buttons, and the browsers that show one zone at a time behind tabs.

use super::{NONE, Worded, Wording, seen};
use crate::prompt::Lies;
use crate::protocol::{Side, ZoneName};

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

/// The words of a tab that shows the cards of one zone, where Arena has words for it: the
/// viewer's library and graveyard, and the opponent's graveyard.
pub(in crate::prompt) const fn zone_tab(lies: Lies) -> Option<Worded> {
    Some(match (lies.player, lies.zone) {
        (Side::You, ZoneName::Library) => seen("Your Library", ZONES),
        (Side::You, ZoneName::Graveyard) => seen(
            "Your Graveyard",
            &[
                "WQiYBv23buw 35:54.5",
                "2VW6ZzmS8U4 6:14.0",
                "XQi0k3X_Zu0 4:39.0",
            ],
        ),
        (Side::Opponent, ZoneName::Graveyard) => seen(
            "Opponent Graveyard",
            &["WQiYBv23buw 35:54.5", "2VW6ZzmS8U4 6:14.0"],
        ),
        _ => return None,
    })
}

/// Every tab's words, for the tests that hold the words to their sources.
#[cfg(test)]
pub(in crate::prompt) fn zone_tabs() -> impl Iterator<Item = Worded> {
    [Side::You, Side::Opponent].into_iter().flat_map(|player| {
        [
            ZoneName::Library,
            ZoneName::Graveyard,
            ZoneName::Hand,
            ZoneName::Exile,
        ]
        .into_iter()
        .filter_map(move |zone| zone_tab(Lies { player, zone }))
    })
}

/// Where the recordings show a choice of cards from two zones: Doomsday's search of its
/// caster's library and graveyard.
const ZONES: &[&str] = &["XQi0k3X_Zu0 4:39.0", "XQi0k3X_Zu0 5:40.0"];

/// The browser of a choice of cards from two zones of the player who chooses, one zone shown
/// at a time behind its tab, answered by "Done" with no count.
pub(in crate::prompt) const ZONES_BROWSER: Wording = Wording {
    title: seen("Choose Cards", ZONES),
    subtitle: seen(
        "Click a zone name on the left to view that zone. Choose a card by clicking it.",
        ZONES,
    ),
    confirm: seen("Done", ZONES),
    ..NONE
};

/// An Aura's target instruction.
pub(in crate::prompt) const GRAVEYARD_AURA_TARGET: Worded =
    seen("Target {what} in a graveyard.", &["WQiYBv23buw 32:31.5"]);
