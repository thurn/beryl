//! What the prompt wording's messages are filled from.

use vellum_engine::Zone;

/// What fills a message's variables (the module comment of `wording.rs` lists them): the
/// record's numbers and cost, and the names and places the view gives.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Holes<'a> {
    pub count: u16,
    pub most: u16,
    /// The decision can end its picks without choosing an object.
    pub optional: bool,
    /// The record's mana cost, if it has one.
    pub cost: Option<&'a str>,
    pub source: Option<&'a str>,
    /// The spell or ability that asks is another player's, not the deciding player's.
    pub foreign: bool,
    /// One card the filter of the asking spell or ability describes, with its article, or
    /// without it after "up to one" where an optional target pick names its target.
    pub what: Option<&'a str>,
    /// The zone the card asked about lies in.
    pub from: Option<Zone>,
    /// What the spell or ability that asks does, where its prompt is worded after it.
    pub does: Does,
}

/// What the ability that asks does, for the prompts Arena words after it: the discard of
/// connive says what a nonland card gets, modular's question what it moves, and the play of
/// a hidden card is its own offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Does {
    #[default]
    Nothing,
    Connive,
    Modular,
    PlayCard,
}
