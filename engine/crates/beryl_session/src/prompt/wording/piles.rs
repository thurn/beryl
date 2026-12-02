//! Pile and order-end labels for split and order prompts.

use beryl_engine::card::{Part, Place, Prompt, Purpose, Shape};

use super::{BLANK, Worded, composed, seen};

/// A scry's piles.
const SCRY: &[&str] = &["IHPV6yRaFlk 19:58.0", "jD7VqaT8VC8 29:41.5"];
/// Cards being ordered.
const ORDER: &[&str] = &["yvNZVakbnrQ 22:50.5", "SN9QFe2kM4Y 29:52.0"];

/// What `place` is called over its pile of a split for `purpose`. A scry's piles are "BOTTOM"
/// and "TOP"; cards being ordered lie between "Bottom" and "Top"; a pile that is a zone has the
/// zone's name ("Graveyard" and "Library" under an explore and a surveil). "Hand", "Exile" and
/// "Battlefield" are composed on those, and so is the pile of the cards that go nowhere: the
/// hand cards are put back from.
pub(crate) const fn pile_word(purpose: Purpose, place: Place) -> Worded {
    match (place, purpose) {
        // Cards put back come from the hand, where the rest of them stay.
        (Place::Hand, _) | (Place::None, Purpose::PutBack) => composed("Hand"),
        (Place::None, _) => BLANK,
        (Place::Top | Place::OnTop, Purpose::Scry) => seen("TOP", SCRY),
        (Place::Bottom, Purpose::Scry) => seen("BOTTOM", SCRY),
        (Place::Top | Place::OnTop, Purpose::Surveil) => {
            seen("Library", &["2VW6ZzmS8U4 12:47.0", "3SEgIYXJgdQ 7:04.5"])
        }
        (Place::Top | Place::OnTop, _) => seen("Top", ORDER),
        (Place::Bottom, _) => seen("Bottom", ORDER),
        (Place::Graveyard, _) => seen("Graveyard", &["RwKoGGUmw2k 23:00.5", "gIhJjyoJ0_M 27:44.0"]),
        (Place::Exile, _) => composed("Exile"),
        (Place::Battlefield, _) => composed("Battlefield"),
    }
}

/// What the two ends of the order `prompt` asks are called, the left and then the right. Arena
/// writes "Last" under the left of its browser of triggers and "First" under the right, and
/// "Bottom" under the left of its "Order Cards" browser and "Top" under the right, for cards
/// ordered on top of a library (Ponder, Brainstorm). A split's prompt is such an order where it
/// opens at its second part, the first pile's cards dealt out, with the rest bound for the
/// library. Scry and surveil name their piles instead (`pile_word`).
pub(crate) const fn end_words(prompt: &Prompt) -> Option<[Worded; 2]> {
    const TRIGGERS: &[&str] = &["UrGalw_f35w 56:30.5", "iRr-GeSF0lI 1:01:01.0"];
    const LIBRARY: &[&str] = &["Qrd11-wXZrk 8:04.0", "AhTcvQ-lQQQ 4:59.0"];
    match prompt.purpose {
        Purpose::TriggerOrder => Some([seen("Last", TRIGGERS), seen("First", TRIGGERS)]),
        Purpose::Scry | Purpose::Surveil => None,
        purpose
            if matches!(purpose.shape(), Shape::Split)
                && matches!(prompt.part, Part::Second)
                && matches!(prompt.places[1], Place::Top | Place::OnTop | Place::Bottom) =>
        {
            Some([seen("Bottom", LIBRARY), seen("Top", LIBRARY)])
        }
        _ => None,
    }
}
