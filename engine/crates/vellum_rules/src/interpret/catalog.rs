//! Asking a player for a value of a catalog: a color, a creature type or a card name
//! ([`ChosenValue`]), in the catalog prompt shape ([`vellum_card::prompt::Shape::Catalog`]).
//!
//! The question offers one [`Opt::Number`] per value, numbered as [`ChosenValue::candidates`]
//! numbers them, so a recorded answer names the same value in every run that asks it. A
//! permanent asks it as it enters ([`crate::replacement`]); a resolving spell or ability asks it
//! through [`crate::interpret::choices::catalog`].
//!
//! A decision has at most [`OPTIONS`] options, and a game of two large decks has more card
//! names than that. A long catalog is asked in pages ([`page`]), by a resolution and by a
//! permanent as it enters ([`entering_page`]) alike: the first
//! [`PAGE`] values, then "another card" ([`ANOTHER`]), which opens the next page, until the last
//! page, whose "another card" is the value that stands for names no card of the game has. A
//! catalog that fits one decision is one page, asked as it always was.
//!
//! Implements: none. Builds and decodes catalog decisions.

use vellum_card::prompt::Purpose;
use vellum_card::{ChosenKind, Filter};
use vellum_kernel::chosen::{ANOTHER, ChosenValue};

use crate::bitboard::Bitboard;
use crate::card::Prompt;
use crate::decision::{CatalogPage, Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::table::GameTable;

/// The page from the `start`th value on of the question that asks `player` for the value of
/// `kind` the permanent in `slot` chooses as it enters ([`vellum_card::Rewrite::Choose`]), and
/// whether a later page follows it ([`page`]). With `among`, only the names of cards that
/// filter accepts are offered, as "choose a nonland card name" says
/// ([`crate::interpret::named::card_kind_passes`]), with the purpose a resolution's choice of
/// such a name has.
pub(crate) fn entering_page<L: Layout>(
    t: &GameTable,
    player: Seat,
    (kind, among): (ChosenKind, Option<&'static Filter>),
    slot: L::Slot,
    start: usize,
) -> Result<(Decision<L>, bool), Full> {
    let about = Bitboard::single(slot);
    match among {
        None => page(
            t,
            player,
            kind,
            (Prompt::new(kind.purpose()), about),
            |_| true,
            start,
        ),
        Some(&filter) => {
            let prompt = Prompt::new(Purpose::CardNameOfKind);
            let keep = |n| crate::interpret::named::card_kind_passes(t, filter, n, player);
            page(t, player, kind, (prompt, about), keep, start)
        }
    }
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
        options.push(Opt::Number(L::Count::from(n)))?;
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
    if more && kind == ChosenKind::CardName {
        let mut names = values().skip(start);
        let offered = std::array::from_fn(|_| names.next().expect("a full catalog page"));
        let page = CatalogPage::new(offered, names);
        return Ok((
            Decision::catalog_page(player, prompt, page).about(about),
            true,
        ));
    }
    let mut options: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for n in values().skip(start).take(if more { PAGE } else { left }) {
        options.push(Opt::Number(L::Count::from(n)))?;
    }
    if another {
        options.push(Opt::Number(L::Count::from(ANOTHER)))?;
    }
    let d = Decision::options(player, DecisionKind::ChooseObject, options, prompt).about(about);
    Ok((d, more))
}

/// The value of `kind` that the answer `opt` to a [`decision`] of that kind names.
pub(crate) fn value<L: Layout>(kind: ChosenKind, opt: Option<Opt<L>>) -> ChosenValue<L> {
    match opt {
        Some(Opt::Number(n)) => {
            ChosenValue::of_number(kind, vellum_kernel::UnsignedNumber::to_u8_saturating(n))
        }
        _ => None,
    }
    .expect("an answer among a catalog's numbers")
}
