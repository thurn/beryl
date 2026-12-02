//! Builders for effects that turn or reveal cards.

use crate::effect::{Condition, Effect, Objects, Players};
use crate::filter::Filter;

/// [`Effect::Transform`]: turn a transforming permanent to its other face.
pub const fn transform(objects: Objects) -> Effect {
    Effect::Transform(objects)
}

/// [`Effect::Flip`]: change a permanent's status to flipped.
pub const fn flip(objects: Objects) -> Effect {
    Effect::Flip(objects)
}

/// [`Effect::Reveal`]: show cards to every player.
pub const fn reveal(objects: Objects) -> Effect {
    Effect::Reveal(objects)
}

/// [`Effect::RevealUntil`]: "[player] reveals cards from the top of their library until they
/// reveal a [filter] card", one card at a time, stopping after the first card the filter
/// accepts. With no such card the whole library is revealed (CR 609.3, quoted on [`Effect`]).
/// The cards stay in the library. The outcome, [`Objects::Those`], is every card revealed, and
/// [`Objects::LastOfThose`] is the one the filter accepted.
pub const fn reveal_until(player: Players, filter: Filter) -> Effect {
    Effect::RevealUntil { player, filter }
}

/// [`Effect::ReturnTransformed`]: "return [cards] to the battlefield transformed under their
/// owners' control".
pub const fn return_transformed(cards: Objects) -> Effect {
    Effect::ReturnTransformed { cards, under: None }
}

/// [`Effect::ReturnTransformed`]: "return [cards] to the battlefield transformed
/// under [player's] control".
pub const fn return_transformed_under(cards: Objects, controller: Players) -> Effect {
    Effect::ReturnTransformed {
        cards,
        under: Some(controller),
    }
}

/// [`Effect::Meld`]: "exile them, then meld them into [result]", where the partner is a
/// permanent `partner` accepts.
pub const fn meld(partner: Filter) -> Effect {
    Effect::Meld(partner)
}

/// [`Condition::MeldPair`]: "if you both own and control this and a [filter] named [its
/// partner]".
pub const fn own_and_control_meld_pair(partner: Filter) -> Condition {
    Condition::MeldPair(partner)
}
