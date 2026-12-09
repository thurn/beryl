//! The tabs of the browsers that show one zone at a time.

use vellum_messages::Msg;

use crate::prompt::Lies;
use crate::protocol::{Side, ZoneName};

/// The words of a tab that shows the cards of one zone, where Arena has words for it: the
/// viewer's library and graveyard, and the opponent's graveyard.
pub(in crate::prompt) fn zone_tab(lies: Lies) -> Option<Msg> {
    Some(match (lies.player, lies.zone) {
        (Side::You, ZoneName::Library) => Msg::prompt_zone_tab_your_library(),
        (Side::You, ZoneName::Graveyard) => Msg::prompt_zone_tab_your_graveyard(),
        (Side::Opponent, ZoneName::Graveyard) => Msg::prompt_zone_tab_opponent_graveyard(),
        _ => return None,
    })
}
