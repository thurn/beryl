//! What each pile on the table is called.

use vellum_messages::Msg;
use vellum_protocol::protocol::{Side, ZoneName};

use super::pile::{PILE_SLOTS, PileShown};
use crate::words::Words;

/// What a pile is called: "Your library", "Opponent's graveyard", or "Library" for a shared pile.
#[must_use]
pub fn pile_name(words: &Words, side: Option<Side>, zone: ZoneName) -> String {
    let message = match (side, zone) {
        (Some(Side::YOU), ZoneName::Library) => Msg::hud_pile_your_library(),
        (Some(Side::YOU), ZoneName::Graveyard) => Msg::hud_pile_your_graveyard(),
        (Some(Side::YOU), _) => Msg::hud_pile_your_exile(),
        (Some(Side::OPPONENT), ZoneName::Library) => Msg::hud_pile_opponent_library(),
        (Some(Side::OPPONENT), ZoneName::Graveyard) => Msg::hud_pile_opponent_graveyard(),
        (Some(Side::OPPONENT), _) => Msg::hud_pile_opponent_exile(),
        (Some(_), _) => unreachable!("two seats"),
        (None, ZoneName::Library) => Msg::hud_pile_shared_library(),
        (None, ZoneName::Graveyard) => Msg::hud_pile_shared_graveyard(),
        (None, _) => Msg::hud_pile_shared_exile(),
    };
    words.format(&message)
}

/// The name of each of the nine piles, in the order of `PileShown::of_index`, so that a frame
/// names its piles without formatting.
#[must_use]
pub fn pile_names(words: &Words) -> [String; PILE_SLOTS] {
    std::array::from_fn(|index| {
        let (side, zone) = PileShown::of_index(index);
        pile_name(words, side, zone)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pile names read as they did when they were string literals.
    #[test]
    fn pile_names_read_as_they_did_before_they_were_messages() {
        let words = crate::words::english();
        let old = [
            "Your library",
            "Your graveyard",
            "Your exile",
            "Opponent's library",
            "Opponent's graveyard",
            "Opponent's exile",
            "Library",
            "Graveyard",
            "Exile",
        ];
        assert_eq!(pile_names(&words).as_slice(), old.as_slice());
    }
}
