//! Prompt wording by purpose ([`wording`]) and how its templates are filled ([`Holes`]).
//!
//! Each purpose has a title, an optional subtitle and button labels. Its wording can also
//! depend on the decision's part, count or zones.
//!
//! # Arena's words
//!
//! The words are MTG Arena's, exactly, case and punctuation too. The comment above
//! each message gives the moments of the recordings that show it, as `<recording id> <time>`
//! for `just video film` (two recordings where two show it), or says that it is composed.
//! Three things hold throughout:
//!
//! - A browser can show a heading and a line under it. A private look that takes cards into
//!   the hand and bottoms the rest shows "Choose One" or "Choose Two" over the instruction
//!   (`SN9QFe2kM4Y` 54:07.5, 27:05.0). The heading of a sorting tray names the action, as
//!   "Surveil" does over the instructions for dragging (`iRr-GeSF0lI` 1:01:36.5).
//! - A prompt that picks is confirmed by "Submit" and the number picked, a browser that
//!   arranges by "Done", a "may" by "Take Action" or "Decline"; what a cast asks is taken back
//!   by "Cancel" ([`cancel_word`]).
//! - Arena words many prompts from the text of the card that asks ("Target a creature.",
//!   "Search for a basic land card."). The record carries no such text. Where the decision
//!   names the filter its candidates passed, a look or a search says it (`what`);
//!   otherwise the entry says what Arena says of any card ("Search for a card.") or is
//!   composed from it.
//!
//! A composed string is not in the recordings: it is put together from the nearest one that
//! is, and an entry of `data/ui-conventions.json` whose name begins "Words:" quotes it
//! (`ui_conventions_quotes_every_composed_word` holds the two together).
//!
//! # Messages and holes
//!
//! The words of every purpose are messages in `data/words/en-US/prompts-picks.ftl` (the picks,
//! looks, discards, "may" questions, the target prompts and the shared fragments) and
//! `prompts-purposes.ftl` (the rest), built by [`Holes::said`]; the citation of each is the
//! comment above its message.
//!
//! The holes [`Holes`] carries are the record's and the view's:
//!
//! - `count` and `most`, the record's numbers, and the number's words ("two") that
//!   `prompt-number-word` writes for `most`;
//! - `optional`, whether the decision can end the pick without choosing anything;
//! - `cost`, the record's mana cost as Oracle text writes it;
//! - `source`, the name of the spell or ability that asks;
//! - `what`, one card the filter of the spell or ability that asks describes, with its
//!   article ("an artifact card with mana value 1 or less"), where the decision names one;
//! - `from`, where the card asked about lies when not on the battlefield (" from your
//!   graveyard"), or nothing;
//! - `picked` and `of`, how many are picked and how many the prompt takes: the prompt's state,
//!   which the client adds when it formats.

use vellum_engine::card::Purpose;
use vellum_messages::Msg;

mod chooser;
mod holes;
mod piles;
mod priority;
mod purposes;
mod said;
mod ways;
pub(super) use chooser::zone_tab;
pub(crate) use holes::{Does, Holes};
pub(crate) use piles::{end_words, pile_word};
pub(crate) use priority::{PassLeads, pass_words};
#[cfg(test)]
pub(crate) use said::Said;
pub(crate) use said::{counted, mode_subtitle};
pub(super) use ways::{cast_caption, improvise_caption, improvise_mana_label, keyword_caption};

/// Tiered's rules name and its single-choice instruction, adapted from Arena's Spree chooser
/// (`iRr-GeSF0lI 24:13.0, 36:28.5`).
pub(super) fn tiered_words() -> (Msg, Msg) {
    (Msg::prompt_tiered_title(), Msg::prompt_tiered_subtitle())
}

/// Spree's heading and instruction (`iRr-GeSF0lI 24:13.0, 36:28.5`).
pub(super) fn spree_words() -> (Msg, Msg) {
    (Msg::prompt_spree_title(), Msg::prompt_spree_subtitle())
}

/// The title of a mode's target prompt: "Target a creature. (1 of 2)". `subject` is what the
/// mode targets, as the card's rules text says it, or none where the mode names none; the
/// count of which target it is follows where the spell asks more than one.
pub(crate) fn modal_target_title(subject: Option<&str>, pick: usize, total: u8) -> Msg {
    let pick = i64::try_from(pick).unwrap_or(i64::MAX);
    let total = i64::from(total);
    match (subject, total > 1) {
        (Some(what), false) => Msg::prompt_modal_target_title(what),
        (None, false) => Msg::prompt_modal_target_any(),
        (Some(what), true) => Msg::prompt_modal_target_numbered(what, pick, total),
        (None, true) => Msg::prompt_modal_target_any_numbered(pick, total),
    }
}

/// The button that takes a prompt back: "Cancel" under what a cast asks and under a browser of
/// ways to use a card, "Cancel Attacks" and "Cancel Blocks" once a creature is declared.
pub(crate) fn cancel_word(purpose: Purpose) -> Msg {
    match purpose {
        Purpose::Attack => Msg::prompt_cancel_attacks(),
        Purpose::Block => Msg::prompt_cancel_blocks(),
        _ => Msg::prompt_cancel(),
    }
}

/// The label of one of learn's actions, a [`Purpose::Learn`] option: "Lesson", "Discard, draw"
/// or "Nothing" (composed, `prompt-learn`).
pub(crate) fn learn_option(option: u8) -> Msg {
    match option {
        Purpose::LEARN_LESSON => Msg::prompt_learn_lesson(),
        Purpose::LEARN_REDRAW => Msg::prompt_learn_redraw(),
        _ => Msg::prompt_learn_nothing(),
    }
}

/// The level printed on each option of the Class chooser.
pub(super) fn class_level(level: u8) -> Msg {
    Msg::prompt_class_level(i64::from(level))
}

#[cfg(test)]
mod tests;

/// The permanent types accepted in one keep choice, with their articles.
fn keep_by_type(category: u16) -> Msg {
    use vellum_engine::card::Types;

    let names: [(Types, fn() -> Msg); 7] = [
        (Types::ARTIFACT, Msg::prompt_keep_by_type_artifact),
        (Types::BATTLE, Msg::prompt_keep_by_type_battle),
        (Types::CREATURE, Msg::prompt_keep_by_type_creature),
        (Types::ENCHANTMENT, Msg::prompt_keep_by_type_enchantment),
        (Types::KINDRED, Msg::prompt_keep_by_type_kindred),
        (Types::LAND, Msg::prompt_keep_by_type_land),
        (Types::PLANESWALKER, Msg::prompt_keep_by_type_planeswalker),
    ];
    let mut types = names
        .into_iter()
        .filter(|&(kind, _)| Types(category).contains(kind))
        .map(|(_, name)| name());
    let what = types
        .next()
        .map_or_else(Msg::prompt_keep_by_type_permanent, |first| {
            types.fold(first, Msg::prompt_keep_by_type_or)
        });
    Msg::prompt_keep_by_type_title(what)
}
