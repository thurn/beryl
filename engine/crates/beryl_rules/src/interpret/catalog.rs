//! Asking a player for a value of a catalog: a color, a creature type or a card name
//! ([`ChosenValue`]), in the catalog prompt shape ([`beryl_card::prompt::Shape::Catalog`]).
//!
//! The question offers one [`Opt::Number`] per value, numbered as [`ChosenValue::candidates`]
//! numbers them, so a recorded answer names the same value in every run that asks it. A
//! permanent asks it as it enters ([`crate::replacement`]); a resolving spell or ability asks it
//! through [`crate::interpret::choices::catalog`].
//!
//! A decision has at most [`OPTIONS`] options, and a game of two large decks has more card
//! names than that. A resolution asks a long catalog in pages ([`page`]): the first
//! [`PAGE`] values, then "another card" ([`ANOTHER`]), which opens the next page, until the last
//! page, whose "another card" is the value that stands for names no card of the game has. A
//! catalog that fits one decision is one page, asked as it always was.
//!
//! Implements: none. Builds and decodes catalog decisions.

use beryl_card::ChosenKind;
use beryl_kernel::chosen::{ANOTHER, ChosenValue};

use crate::bitboard::Bitboard;
use crate::card::Prompt;
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::table::GameTable;

/// The question that asks `player` for a value of `kind`, about the objects `about`: the
/// permanent that chooses it as it enters, or none.
pub(crate) fn decision<L: Layout>(
    t: &GameTable,
    player: Seat,
    kind: ChosenKind,
    about: Bitboard<L::Slot>,
) -> Result<Decision<L>, Full> {
    let prompt = Prompt::new(kind.purpose());
    decision_among(t, player, kind, prompt, about, |_| true)
}

/// The question that asks `player` for one of the values of `kind` that `keep` takes, by
/// number, with `prompt`, about the objects `about`.
pub(crate) fn decision_among<L: Layout>(
    t: &GameTable,
    player: Seat,
    kind: ChosenKind,
    prompt: Prompt,
    about: Bitboard<L::Slot>,
    keep: impl Fn(u8) -> bool,
) -> Result<Decision<L>, Full> {
    let mut options: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for n in ChosenValue::<L>::candidates(t, kind).filter(|&n| keep(n)) {
        options.push(Opt::Number(n))?;
    }
    Ok(Decision::options(player, DecisionKind::ChooseObject, options, prompt).about(about))
}

/// The values a page of a long catalog offers before its "another card" ([`page`]).
pub(crate) const PAGE: usize = OPTIONS - 1;

/// The page of the question that asks `player` for one of the values of `kind` that `keep`
/// takes, with `prompt`, about the objects `about`, that offers the values from the `start`th
/// on, and whether a later page follows it. Each page but the last offers [`PAGE`] values and
/// then [`ANOTHER`], which opens the next; the last offers the rest, with [`ANOTHER`] last where
/// the kind has it. A catalog without [`ANOTHER`] (a color, a word) is never long enough to
/// need a second page, and one that would be is [`Full`].
///
/// Out of line: a long catalog is a card name in a game of large decks.
#[inline(never)]
pub(crate) fn page<L: Layout>(
    t: &GameTable,
    player: Seat,
    kind: ChosenKind,
    (prompt, about): (Prompt, Bitboard<L::Slot>),
    keep: impl Fn(u8) -> bool,
    start: usize,
) -> Result<(Decision<L>, bool), Full> {
    let values = || ChosenValue::<L>::candidates(t, kind).filter(|&n| n != ANOTHER && keep(n));
    let another = ChosenValue::<L>::candidates(t, kind).any(|n| n == ANOTHER) && keep(ANOTHER);
    let left = values().skip(start).count();
    let more = another && left + 1 > OPTIONS;
    let mut options: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for n in values().skip(start).take(if more { PAGE } else { left }) {
        options.push(Opt::Number(n))?;
    }
    if another {
        options.push(Opt::Number(ANOTHER))?;
    }
    let d = Decision::options(player, DecisionKind::ChooseObject, options, prompt).about(about);
    Ok((d, more))
}

/// The value of `kind` that the answer `opt` to a [`decision`] of that kind names.
pub(crate) fn value<L: Layout>(kind: ChosenKind, opt: Option<Opt<L>>) -> ChosenValue<L> {
    match opt {
        Some(Opt::Number(n)) => ChosenValue::of_number(kind, n),
        _ => None,
    }
    .expect("an answer among a catalog's numbers")
}
