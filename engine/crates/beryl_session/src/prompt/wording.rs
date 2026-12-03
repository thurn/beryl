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
//! # Holes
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

use beryl_engine::card::{Place, Purpose};
use beryl_messages::Msg;

mod chooser;
mod holes;
mod piles;
mod priority;
mod purposes;
mod ways;
use chooser::SUBMIT;
#[cfg(test)]
use chooser::zone_tabs;
pub(super) use chooser::{
    GRAVEYARD_AURA_TARGET, GRAVEYARD_TARGET, SUBMIT_NONE, ZONES_BROWSER, zone_tab,
};
pub(crate) use holes::Holes;
pub(crate) use piles::{end_words, pile_word};
pub(crate) use priority::{PassLeads, pass_words};
pub(crate) use purposes::wording;
pub(crate) use ways::companion_action;
pub(super) use ways::{
    KICKER_OPTIONS, TAP_FOR_IMPROVISE, cast_caption, improvise_caption, improvise_mana_label,
};

/// The text of wording the session composes itself, which a view carries as a literal: the
/// session fills in a title's holes and a button's count on that text. A message with an id
/// gives its id, as no wording the session edits has one.
pub(crate) fn text(msg: &Msg) -> &str {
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

/// The filter under "Choose One" on an opponent's hand.
pub(super) const CHOOSE_FROM_HAND: Worded = seen(
    "Choose {what}.",
    &["3SEgIYXJgdQ 6:33.0", "3SEgIYXJgdQ 8:39.0"],
);

/// A choice from cards revealed to both players, rather than looked at in private: "Choose
/// One" over "Put a permanent card into your hand?".
pub(super) const CHOOSE_FROM_REVEAL: Wording = Wording {
    subtitle: seen("Put {what} into your hand?", &["FGsR_FGChOU 37:08.0"]),
    ..picks(seen("Choose One", &["FGsR_FGChOU 37:08.0"]))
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

/// Heading and button of a private look.
pub(crate) const SEEN_CARDS: (Worded, Worded) = (
    seen("Seen Cards", &["2VW6ZzmS8U4 8:43.0", "2VW6ZzmS8U4 12:35.0"]),
    DONE,
);

/// The buttons of a "may": "Exile that card from your graveyard?", "Search your library for an
/// artifact card with mana value 1 or less?" (`gIhJjyoJ0_M 47:25.0`, `SswBO8aOOgc 42:35.5`).
const TAKE_ACTION: Worded = seen(
    "Take Action",
    &["3sEoP_s4DQE 17:44.0", "5UHzpVvUkfI 25:00.5"],
);

/// The button that takes nothing: beside "Take Action", under a search, under a look that may
/// take a card (`IHPV6yRaFlk 28:19.5`, `qF4GF-vfc8Y 30:13.0`), under a card offered to cast
/// (`XYkigNjhINU 19:07.5`, `jD7VqaT8VC8 49:52.0`).
const DECLINE: Worded = seen("Decline", &["SswBO8aOOgc 42:37.0", "pE4XSNi-nZc 34:00.5"]);

/// A spell copy's player target.
pub(super) const RETARGET_PLAYER: Worded = seen(
    "Target a player.",
    &["3SEgIYXJgdQ 44:52.0", "tovCPHl-gOM 15:37.0"],
);

/// "Auto Pay", under a cost being paid.
const AUTO_PAY: Worded = seen("Auto Pay", &["0VsYGs88NXA 20:46.0", "SswBO8aOOgc 23:48.5"]);

/// A prompt that picks, with its title. Where picking nothing is an answer, submitting none
/// gives it, unless the purpose has a word of its own for that.
const fn picks(title: Worded) -> Wording {
    Wording {
        title,
        confirm: SUBMIT,
        counted: SUBMIT,
        decline: SUBMIT_NONE,
        ..NONE
    }
}

/// A browser that arranges, with its title.
const fn arranges(title: Worded) -> Wording {
    Wording {
        title,
        confirm: DONE,
        ..NONE
    }
}

/// A "may", with its question.
const fn may(title: Worded) -> Wording {
    Wording {
        title,
        yes: TAKE_ACTION,
        no: DECLINE,
        ..NONE
    }
}

/// What a look at cards asks when it sends some of them to `to`: a question when taking none
/// is allowed. Arena has the hand's ("Put one of them into your hand.", "Put two of them into
/// your hand."), exile's ("Exile one of them.") and the library's ("Put one of them into your
/// library.", `qF4GF-vfc8Y 40:12.5`: Beryl names the end the cards go to, "on top of your
/// library" or "on the bottom of your library", because a look that sends one card to each end
/// otherwise asks the same sentence twice), and ends a "may" with a question mark ("Reveal a
/// noncreature, nonland card?", `IHPV6yRaFlk 28:19.5`, `iRr-GeSF0lI 31:13.0`; "Exile a nonland
/// card?", `qF4GF-vfc8Y 30:13.0`). The library's, the graveyard's and the battlefield's are
/// composed, and so is each question.
const fn of_them(to: Place, asks: bool) -> Worded {
    const HAND: &[&str] = &[
        "3sEoP_s4DQE 56:54.0",
        "qF4GF-vfc8Y 18:56.0",
        "SN9QFe2kM4Y 27:05.0",
    ];
    match (to, asks) {
        (Place::Hand, false) => seen("Put {most:words} of them into your hand.", HAND),
        (Place::Hand, true) => composed("Put {most:words} of them into your hand?"),
        (Place::Exile, false) => seen(
            "Exile {most:words} of them.",
            &["3sEoP_s4DQE 1:03:15.5", "jD7VqaT8VC8 37:36.5"],
        ),
        (Place::Exile, true) => composed("Exile {most:words} of them?"),
        (Place::Top | Place::OnTop, false) => {
            composed("Put {most:words} of them on top of your library.")
        }
        (Place::Top | Place::OnTop, true) => {
            composed("Put {most:words} of them on top of your library?")
        }
        (Place::Bottom, false) => {
            composed("Put {most:words} of them on the bottom of your library.")
        }
        (Place::Bottom, true) => {
            composed("Put {most:words} of them on the bottom of your library?")
        }
        (Place::Graveyard, false) => composed("Put {most:words} of them into your graveyard."),
        (Place::Graveyard, true) => composed("Put {most:words} of them into your graveyard?"),
        (Place::Battlefield, false) => composed("Put {most:words} of them onto the battlefield."),
        (Place::Battlefield, true) => composed("Put {most:words} of them onto the battlefield?"),
        // A browser's heading.
        (Place::None, _) => seen(
            "Choose One",
            &["5UHzpVvUkfI 25:17.0", "IHPV6yRaFlk 28:19.5"],
        ),
    }
}

/// What a look at cards asks when the decision names the filter its one card passes, as
/// [`of_them`] does with that card in place of "one of them": Arena's "Put an artifact,
/// creature, enchantment, or land card onto the battlefield?" and "Exile a nonland card?". The
/// others are composed on them. None where the look sends its cards nowhere.
const fn of_what(to: Place, asks: bool) -> Option<Worded> {
    Some(match (to, asks) {
        (Place::Hand, false) => composed("Put {what} into your hand."),
        (Place::Hand, true) => composed("Put {what} into your hand?"),
        (Place::Exile, false) => composed("Exile {what}."),
        (Place::Exile, true) => seen(
            "Exile {what}?",
            &["qF4GF-vfc8Y 30:13.0", "3SEgIYXJgdQ 15:20.8"],
        ),
        (Place::Top | Place::OnTop, false) => composed("Put {what} on top of your library."),
        (Place::Top | Place::OnTop, true) => composed("Put {what} on top of your library?"),
        (Place::Bottom, false) => composed("Put {what} on the bottom of your library."),
        (Place::Bottom, true) => composed("Put {what} on the bottom of your library?"),
        (Place::Graveyard, false) => composed("Put {what} into your graveyard."),
        (Place::Graveyard, true) => composed("Put {what} into your graveyard?"),
        (Place::Battlefield, false) => composed("Put {what} onto the battlefield."),
        (Place::Battlefield, true) => seen(
            "Put {what} onto the battlefield?",
            &["sybcO8S7x6A 26:33.5", "nBj2ikeYCtk 17:02.5"],
        ),
        (Place::None, _) => return None,
    })
}

/// A prompt that picks, titled `named` where the decision names what it takes and `plain`
/// where it does not.
const fn picks_named(named: Option<Worded>, plain: Worded) -> Wording {
    match named {
        Some(title) => Wording {
            title,
            unnamed: plain,
            ..picks(BLANK)
        },
        None => picks(plain),
    }
}

/// The heading that asks for one card of a browser.
const CHOOSE_ONE: Worded = seen(
    "Choose One",
    &["5UHzpVvUkfI 25:17.0", "3sEoP_s4DQE 27:04.5"],
);

/// A browser's heading for choosing `most` cards: "Choose One", "Choose Two", "Choose 3",
/// "Choose 5".
const fn choose_count(most: u16) -> Worded {
    match most {
        0 | 1 => CHOOSE_ONE,
        2 => seen(
            "Choose Two",
            &["I3Te0m1bBFw 29:36.5", "SN9QFe2kM4Y 27:05.0"],
        ),
        _ => seen(
            "Choose {most}",
            &[
                "9-iWvWANENU 34:25.7",
                "XYkigNjhINU 29:38.0",
                "T83EnnSBzLA 8:58.1",
            ],
        ),
    }
}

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

/// The title of a target prompt for a mode of a modal spell: what the mode targets, as
/// "Target a creature." (`0VsYGs88NXA 25:33.5`) or, of a mode that names none, "Choose any
/// target.", and which of the targets it is where the spell asks more than one.
const MODAL_TARGET: Worded = seen("Target {what}.", &["0VsYGs88NXA 25:33.5"]);
const MODAL_ANY_TARGET: Worded = seen(
    "Choose any target.",
    &["I3Te0m1bBFw 32:12.0", "IEXcjBn3BXk 38:17.5"],
);
const MODAL_PICK: Worded = seen(" ({pick} of {total})", &["iRr-GeSF0lI 1:04:37.5"]);

/// The title of a mode's target prompt: "Target a creature. (1 of 2)".
pub(crate) fn modal_target_title(subject: Option<&str>, pick: usize, total: u8) -> String {
    let mut title = subject.map_or_else(
        || MODAL_ANY_TARGET.text.to_owned(),
        |s| MODAL_TARGET.text.replace("{what}", s),
    );
    if total > 1 {
        title.push_str(
            &MODAL_PICK
                .text
                .replace("{pick}", &pick.to_string())
                .replace("{total}", &total.to_string()),
        );
    }
    title
}

/// The line under the title of a mode chooser: "Choose options." where one mode is chosen,
/// and how many are left where several are, which may repeat.
pub(crate) const fn mode_subtitle(multiple: bool, repeat: bool) -> Worded {
    if !multiple {
        seen("Choose options.", &["gIhJjyoJ0_M 25:26.5"])
    } else if repeat {
        seen(
            "You may choose the same option more than once, {most} options remaining",
            &["iRr-GeSF0lI 1:04:35.5"],
        )
    } else {
        // Composed from the remaining-options line in the repeated chooser.
        composed("{most} options remaining")
    }
}

/// The button that takes a prompt back: "Cancel" under what a cast asks and under a browser of
/// ways to use a card (`0VsYGs88NXA 18:50.0`), "Cancel Attacks" and "Cancel Blocks" once a
/// creature is declared.
pub(crate) const fn cancel_word(purpose: Purpose) -> Worded {
    match purpose {
        Purpose::Attack => seen(
            "Cancel Attacks",
            &["0VsYGs88NXA 27:29.5", "3sEoP_s4DQE 26:21.0"],
        ),
        Purpose::Block => seen(
            "Cancel Blocks",
            &["0VsYGs88NXA 18:13.0", "5UHzpVvUkfI 22:53.5"],
        ),
        _ => seen("Cancel", &["0VsYGs88NXA 20:46.0", "3sEoP_s4DQE 39:01.5"]),
    }
}

/// The level printed on each option of the Class chooser.
pub(super) const CLASS_LEVEL: Worded = seen("Level {level}", &["TbrYIs2juCw 55:26.45"]);

pub(super) fn class_level(level: u8) -> String {
    CLASS_LEVEL.text.replace("{level}", &level.to_string())
}

#[cfg(test)]
mod tests;
