//! Pile and order-end labels for split and order prompts. The words are messages of
//! `data/words/en-US/prompts-ways.ftl`, each with the recording it comes from.

use vellum_engine::card::{Part, Place, Prompt, Purpose, Shape};
use vellum_messages::Msg;

/// What `place` is called over its pile of a split for `purpose`. A scry's piles are "BOTTOM"
/// and "TOP"; cards being ordered lie between "Bottom" and "Top"; a pile that is a zone has the
/// zone's name ("Graveyard" and "Library" under an explore and a surveil). "Hand", "Exile" and
/// "Battlefield" are composed on those, and so is the pile of the cards that go nowhere: the
/// hand cards are put back from. A place with no pile has an empty message.
pub(crate) fn pile_word(purpose: Purpose, place: Place) -> Msg {
    match (place, purpose) {
        // Cards put back come from the hand, where the rest of them stay.
        (Place::Hand, _) | (Place::None, Purpose::PutBack) => Msg::prompt_pile_hand(),
        (Place::None, _) => Msg::default(),
        (Place::Top | Place::OnTop, Purpose::Scry) => Msg::prompt_pile_scry_top(),
        (Place::Bottom, Purpose::Scry) => Msg::prompt_pile_scry_bottom(),
        (Place::Top | Place::OnTop, Purpose::Surveil) => Msg::prompt_pile_library(),
        (Place::Top | Place::OnTop, _) => Msg::prompt_pile_top(),
        (Place::Bottom, _) => Msg::prompt_pile_bottom(),
        (Place::Graveyard, _) => Msg::prompt_pile_graveyard(),
        (Place::Exile, _) => Msg::prompt_pile_exile(),
        (Place::Battlefield, _) => Msg::prompt_pile_battlefield(),
    }
}

/// What the two ends of the order `prompt` asks are called, the left and then the right. Arena
/// writes "Last" under the left of its browser of triggers and "First" under the right, and
/// "Bottom" under the left of its "Order Cards" browser and "Top" under the right, for cards
/// ordered on top of a library (Ponder, Brainstorm). A split's prompt is such an order where it
/// opens at its second part, the first pile's cards dealt out, with the rest bound for the
/// library. Scry and surveil name their piles instead (`pile_word`).
pub(crate) fn end_words(prompt: &Prompt) -> Option<[Msg; 2]> {
    match prompt.purpose {
        Purpose::TriggerOrder => Some([Msg::prompt_pile_last(), Msg::prompt_pile_first()]),
        Purpose::Scry | Purpose::Surveil => None,
        purpose
            if matches!(purpose.shape(), Shape::Split)
                && matches!(prompt.part, Part::Second)
                && matches!(prompt.places[1], Place::Top | Place::OnTop | Place::Bottom) =>
        {
            Some([Msg::prompt_pile_bottom(), Msg::prompt_pile_top()])
        }
        _ => None,
    }
}
