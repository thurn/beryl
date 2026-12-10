//! How a game ended, and the abilities that name its cause.

use serde::{Deserialize, Serialize};

use super::{Side, Stall};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OutcomeView {
    Win {
        winner: Side,
        /// Why the other player lost.
        reason: LossReason,
        /// The card that made them lose, when one did and the session saw it.
        by: Option<Culprit>,
    },
    Draw,
    /// The engine gave up when a budget or capacity ran out; not a rules outcome.
    Stalled {
        reason: Stall,
    },
}

/// Why a player lost the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LossReason {
    /// [CR 704.5a](https://yawgatog.com/resources/magic-rules/#R7045a): "If a player has 0 or
    /// less life, that player loses the game."
    Life,
    /// [CR 704.5b](https://yawgatog.com/resources/magic-rules/#R7045b): "If a player attempted
    /// to draw a card from a library with no cards in it since the last time state-based
    /// actions were checked, that player loses the game."
    Library,
    /// An effect had the other player win
    /// ([CR 104.2b](https://yawgatog.com/resources/magic-rules/#R1042b)): "An effect may state
    /// that a player wins the game."
    Effect,
    /// [CR 104.3a](https://yawgatog.com/resources/magic-rules/#R1043a): "A player can concede
    /// the game at any time."
    Concede,
    /// [CR 704.5c](https://yawgatog.com/resources/magic-rules/#R7045c): "If a player has ten
    /// or more poison counters, that player loses the game."
    Poison,
    /// [CR 704.6c](https://yawgatog.com/resources/magic-rules/#R7046c): "In a Commander game,
    /// a player who's been dealt 21 or more combat damage by the same commander over the course
    /// of the game loses the game."
    CommanderDamage,
}

/// The card that ended the game: the one whose effect had a player win or lose, or the source
/// of the damage that took a player's last life.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Culprit {
    /// The name of its face.
    pub name: String,
    /// Which of its abilities did it, as its card's text orders them; none for a spell, or
    /// for damage.
    pub ability: Option<AbilityRef>,
    /// The ability's rules text, when the printed text of its face has no paragraph that
    /// says it ([`StackItem::Ability`](super::StackItem::Ability)'s `text`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// One of a face's abilities, as its rules text finds it: the `nth` of its `kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbilityRef {
    pub kind: AbilityClass,
    pub nth: u8,
}

/// The kinds of ability a face's rules text tells apart
/// ([CR 113.3](https://yawgatog.com/resources/magic-rules/#R1133)): "There are four general
/// categories of abilities", of which spell abilities have no paragraph of their own and mana
/// abilities are written as activated ones are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AbilityClass {
    Triggered,
    Activated,
    /// A static ability, one that creates a replacement effect included.
    Static,
}

/// Whether a printed paragraph supplies an activated ability for a protocol ability reference.
/// The session uses this when deciding whether to send rendered rules text. The client uses
/// it when building the ability plate that the reference identifies.
///
/// [CR 602.1] describes the format as "[Cost]: [Effect.] [Activation instructions (if any).]"
/// A colon in a keyword's unquoted reminder text also counts, as in "Cycling {2} ({2}, Discard
/// this card: Draw a card.)" ([CR 702.29a]). A bare parenthetical or a quoted activation inside
/// reminder text supplies no plate.
///
/// [CR 602.1]: https://yawgatog.com/resources/magic-rules/#R6021
/// [CR 702.29a]: https://yawgatog.com/resources/magic-rules/#R70229a
#[must_use]
pub fn is_activated_ability_paragraph(paragraph: &str) -> bool {
    let (before, reminder) = paragraph.split_once('(').unwrap_or((paragraph, ""));
    before.contains(':')
        || (!before.trim().is_empty()
            && reminder
                .split(['"', '\u{201c}', '\u{201d}'])
                .step_by(2)
                .any(|part| part.contains(':')))
}

/// Whether a printed paragraph says a triggered ability, for a protocol ability reference.
/// The session and the client count paragraphs with this as they do with
/// [`is_activated_ability_paragraph`], so they agree on which paragraph a reference names.
///
/// [CR 603.1](https://yawgatog.com/resources/magic-rules/#R6031): "Triggered abilities have
/// a trigger condition and an effect. They are written as '[When/Whenever/At] [trigger
/// condition or event], [effect]. [Instructions (if any).]'" A keyword whose reminder text
/// says one, as offspring's does, counts too.
#[must_use]
pub fn is_triggered_ability_paragraph(paragraph: &str) -> bool {
    let lead = ["When", "Whenever", "At"]
        .iter()
        .any(|word| paragraph.strip_prefix(word).is_some_and(word_ends));
    let reminder = paragraph.split_once('(').is_some_and(|(_, inside)| {
        ["when", "When", "whenever", "Whenever", "At the beginning"]
            .iter()
            .any(|word| has_word(inside, word))
    });
    lead || reminder
}

/// Whether `text` holds `word` as a whole word.
fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let starts = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        starts && word_ends(&text[at + word.len()..])
    })
}

/// Whether the text after a word, `rest`, ends that word.
fn word_ends(rest: &str) -> bool {
    rest.chars().next().is_none_or(|c| !c.is_alphanumeric())
}
