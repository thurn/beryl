//! Prompt wording by purpose ([`wording`]) and how its templates are filled ([`Holes`]).
//!
//! Each purpose has a title, an optional subtitle and button labels. Its wording can also
//! depend on the decision's part, count or zones.
//!
//! # Arena's words
//!
//! The words are MTG Arena's, exactly, case and punctuation too. Each string is a [`Worded`],
//! which carries its [`Source`]: the moments of the recordings that show it, as
//! `<recording id> <time>` for `just video film` (two recordings where two show it), or that
//! it is composed. Three things hold throughout:
//!
//! - A browser has a heading and a line under it. The title is the one that asks: the line
//!   where it is a sentence of rules text ("Put two of them into your hand."), the heading
//!   where the line only says how to drag ("Scry", over "Drag cards to put them on the top or
//!   bottom of your library.").
//! - A prompt that picks is confirmed by "Submit" and the number picked, a browser that
//!   arranges by "Done", a "may" by "Take Action" or "Decline"; what a cast asks is taken back
//!   by "Cancel" ([`cancel_word`]).
//! - Arena words many prompts from the text of the card that asks ("Target a creature.",
//!   "Search for a basic land card."). The record carries no such text. Where the decision
//!   names the filter its candidates passed, a look or a search says it (`{what}`);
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
//! looks, discards, "may" questions and the shared fragments) and `prompts-purposes.ftl` (the
//! rest), built by [`Holes::said`]; the citation of each is the comment above its message. The
//! templates below are the strings of the target prompts, which are not moved yet.
//!
//! A template's holes are a closed set, filled from the record and the view:
//!
//! - `{count}` and `{most}`, the record's numbers, and `{most:words}`, its most as rules text
//!   writes a number ("two");
//! - `{cost}`, the record's mana cost as Oracle text writes it;
//! - `{source}`, the name of the spell or ability that asks;
//! - `{name}`, the name of the card asked about;
//! - `{what}`, one card the filter of the spell or ability that asks describes, with its
//!   article ("an artifact card with mana value 1 or less"), where the decision names one;
//! - `{from}`, where the card asked about lies when not on the battlefield (" from your
//!   graveyard"), or nothing;
//! - `{picked}` and `{of}`, how many are picked and how many the prompt takes, and `{s}`, the
//!   plural's letter unless one is picked: the prompt's state, left as written for whoever
//!   holds it.

use beryl_engine::card::Purpose;
use beryl_messages::Msg;

mod chooser;
mod holes;
mod piles;
mod priority;
mod purposes;
mod said;
mod ways;
#[cfg(test)]
use chooser::zone_tabs;
pub(super) use chooser::{
    GRAVEYARD_AURA_TARGET, GRAVEYARD_TARGET, SUBMIT_NONE, ZONES_BROWSER, zone_tab,
};
pub(crate) use holes::Holes;
pub(crate) use piles::{end_words, pile_word};
pub(crate) use priority::{PassLeads, pass_words};
#[cfg(test)]
pub(crate) use said::Said;
pub(crate) use said::{counted, mode_subtitle};
pub(super) use ways::{
    KICKER_OPTIONS, TAP_FOR_IMPROVISE, cast_caption, improvise_caption, improvise_mana_label,
};

/// The text of wording the session composes itself, which a view carries as a literal: the
/// session fills in a title's holes and a button's count on that text. A message with an id
/// gives its id, as no wording the session edits has one.
pub(crate) fn text(msg: &Msg) -> &str {
    debug_assert!(
        matches!(msg, Msg::Literal(_)),
        "{msg:?} has an id: the purposes that hold it keep the message, not its text"
    );
    match msg {
        Msg::Literal(text) => text,
        Msg::Id(id, _) => id.as_str(),
    }
}

/// Where a prompt's words come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// Arena's words, at these moments of its recordings, each `<recording id> <time>`.
    Seen(&'static [&'static str]),
    /// Words Arena does not show, put together from the nearest that it does.
    Composed,
}

/// A string of a prompt, a template whose holes are filled by [`Holes`], with its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Worded {
    pub text: &'static str,
    pub source: Source,
}

/// Arena's words `text`, shown at the moments `at`.
pub(crate) const fn seen(text: &'static str, at: &'static [&'static str]) -> Worded {
    Worded {
        text,
        source: Source::Seen(at),
    }
}

/// The composed words `text`.
pub(crate) const fn composed(text: &'static str) -> Worded {
    Worded {
        text,
        source: Source::Composed,
    }
}

/// No words: the prompt has no such thing.
const BLANK: Worded = seen("", &[]);

/// A purpose's words, each blank where the prompt has no such thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wording {
    /// What the prompt asks.
    pub title: Worded,
    /// The line under the title that says how to answer, where Arena draws one: "Click an
    /// option below to select it." under "Choose One".
    pub subtitle: Worded,
    /// What it asks when a hole of its title has nothing to fill it: a card with no name the
    /// viewer knows, a cost of no mana.
    pub unnamed: Worded,
    /// The button that answers with what is picked.
    pub confirm: Worded,
    /// That button where the prompt takes several and counts them.
    pub counted: Worded,
    /// The button that answers with nothing.
    pub decline: Worded,
    /// The button that answers yes, and the one that answers no.
    pub yes: Worded,
    pub no: Worded,
    /// The button that answers as the session suggests: the payment it worked out, every
    /// creature that can attack.
    pub auto: Worded,
}

#[cfg(test)]
impl Wording {
    /// Every string of the wording, blank or not.
    pub(crate) const fn all(&self) -> [Worded; 9] {
        [
            self.title,
            self.subtitle,
            self.unnamed,
            self.confirm,
            self.counted,
            self.decline,
            self.yes,
            self.no,
            self.auto,
        ]
    }
}

const NONE: Wording = Wording {
    title: BLANK,
    subtitle: BLANK,
    unnamed: BLANK,
    confirm: BLANK,
    counted: BLANK,
    decline: BLANK,
    yes: BLANK,
    no: BLANK,
    auto: BLANK,
};

/// The button under a browser that arranges: a scry, an order of triggers, a mulligan's cards.
const DONE: Worded = seen(
    "Done",
    &[
        "IHPV6yRaFlk 19:58.0",
        "UrGalw_f35w 56:30.5",
        "0VsYGs88NXA 54:21.5",
    ],
);

/// A spell copy's player target.
pub(super) const RETARGET_PLAYER: Worded = seen(
    "Target a player.",
    &["3SEgIYXJgdQ 44:52.0", "tovCPHl-gOM 15:37.0"],
);

/// What a target prompt asks before it takes one of the viewer's own permanents for a removal
/// (UI Conventions, exception 7): the question, and the buttons that answer and take it back.
/// Arena asks "Are You Sure?" over "Do you want to target Nadu, Winged Wisdom with this
/// ability?", answered "Yes" or "No" (`vPdoSA5H5xU 19:31.0`, the one time the recordings show
/// it). The record does not say whether a spell or an ability asks, so the question stops at
/// the name.
pub(crate) const OWN_TARGET: Wording = Wording {
    title: composed("Do you want to target {name}?"),
    unnamed: seen("Are You Sure?", SURE),
    confirm: seen("Yes", SURE),
    decline: seen("No", SURE),
    ..NONE
};
const SURE: &[&str] = &["vPdoSA5H5xU 19:31.0"];

/// What a target prompt among the spells on the stack says: Arena's browser of the stack,
/// "Target a spell.", with nothing picked, and the spell picked while it waits to be confirmed,
/// which is composed.
pub(crate) const AIMED: Wording = Wording {
    title: composed("Target {name}"),
    unnamed: seen(
        "Target a spell.",
        &["jD7VqaT8VC8 17:54.5", "SN9QFe2kM4Y 26:54.0"],
    ),
    ..NONE
};

/// What the button that pays for an X says under its label: the value set, `{n}`. Arena's
/// reads "Pay" over "X = 0".
pub(crate) const X_VALUE: Worded = seen("X = {n}", &["0VsYGs88NXA 55:32.0"]);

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

/// The level printed on each option of the Class chooser.
pub(super) fn class_level(level: u8) -> Msg {
    Msg::prompt_class_level(i64::from(level))
}

#[cfg(test)]
mod tests;
