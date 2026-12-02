//! Pile and order-end labels for split and order prompts.

use beryl_engine::card::{Part, Place, Prompt, Purpose, Shape};

/// What `place` is called over its pile of a split for `purpose`. A scry's piles are "BOTTOM"
/// and "TOP" (`IHPV6yRaFlk 19:58.0`, `jD7VqaT8VC8 29:41.5`); cards being ordered lie between
/// "Bottom" and "Top" (`yvNZVakbnrQ 22:50.5`, `SN9QFe2kM4Y 29:52.0`); a pile that is a zone
/// has the zone's name ("Graveyard" and "Library" under an explore, `RwKoGGUmw2k 23:00.5`,
/// `gIhJjyoJ0_M 27:44.0`). "Hand", "Exile" and "Battlefield" are composed on those, and so is
/// the pile of the cards that go nowhere: the hand cards are put back from.
pub(crate) const fn pile_word(purpose: Purpose, place: Place) -> &'static str {
    match (place, purpose) {
        // Cards put back come from the hand, where the rest of them stay.
        (Place::Hand, _) | (Place::None, Purpose::PutBack) => "Hand",
        (Place::None, _) => "",
        (Place::Top | Place::OnTop, Purpose::Scry) => "TOP",
        (Place::Bottom, Purpose::Scry) => "BOTTOM",
        // Surveil's boxes are "Graveyard" and "Library" (`3SEgIYXJgdQ 7:04.5`,
        // `2VW6ZzmS8U4 12:47.0`).
        (Place::Top | Place::OnTop, Purpose::Surveil) => "Library",
        (Place::Top | Place::OnTop, _) => "Top",
        (Place::Bottom, _) => "Bottom",
        (Place::Graveyard, _) => "Graveyard",
        (Place::Exile, _) => "Exile",
        (Place::Battlefield, _) => "Battlefield",
    }
}

/// What the two ends of the order `prompt` asks are called, the left and then the right. Arena
/// writes "Last" under the left of its browser of triggers and "First" under the right
/// (`UrGalw_f35w 56:30.5`, `iRr-GeSF0lI 1:01:01.0`), and "Bottom" under the left of its
/// "Order Cards" browser and "Top" under the right, for cards ordered on top of a library
/// (Ponder, `Qrd11-wXZrk 8:04.0`; Brainstorm, `AhTcvQ-lQQQ 4:59.0`). A split's prompt is such an
/// order where it opens at its second part, the first pile's cards dealt out, with the rest
/// bound for the library. Scry and surveil name their piles instead (`pile_word`).
pub(crate) const fn end_words(prompt: &Prompt) -> Option<[&'static str; 2]> {
    match prompt.purpose {
        Purpose::TriggerOrder => Some(["Last", "First"]),
        Purpose::Scry | Purpose::Surveil => None,
        purpose
            if matches!(purpose.shape(), Shape::Split)
                && matches!(prompt.part, Part::Second)
                && matches!(prompt.places[1], Place::Top | Place::OnTop | Place::Bottom) =>
        {
            Some(["Bottom", "Top"])
        }
        _ => None,
    }
}
