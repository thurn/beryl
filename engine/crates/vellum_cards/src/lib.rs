//! Vellum's cards: the registry over every set crate under `engine/cards`, the generated
//! [`names`] and the [`decks`].
//!
//! A card's file is `engine/cards/<crate>/<set>/<card>.rs`, by its first printing
//! (`data/set-groups.json`; `just card path <name>` prints it). No list of them is kept by
//! hand: each set crate's build script writes its tables from its directories, and this
//! crate's writes [`CARDS`] and [`scenarios`] over those, crate by crate, then set, then file
//! (`vellum_card_build`). The cards complete from the card store, single-faced
//! creatures with no abilities but keywords the engine has, have no file: each set crate's build
//! writes their definitions from their records. Nothing may depend on that order: a game numbers its cards
//! from its decklists (`GameTable`), and everything else looks a card up by name.

pub mod decks;
#[cfg(feature = "scenarios")]
pub mod derive;
#[cfg(feature = "scenarios")]
pub mod generate;
#[cfg(feature = "scenarios")]
pub mod library;
#[cfg(feature = "scenarios")]
pub mod mutation;
#[cfg(feature = "scenarios")]
pub mod scenario_names;

pub use vellum_card_shared::{designations, props, tokens};

use vellum_card::CardDef;
use vellum_engine::CardTable;

/// Every card name as a constant, so a misspelled card is a compile error: one for each card
/// of the card store. They live in `vellum_card_names`, which no card file is an input of.
pub use vellum_card_names::names;

// `SET_CARDS` and `SET_SCENARIOS`: each set crate's table.
include!(concat!(env!("OUT_DIR"), "/tables.rs"));

// `combos`, a module per file of `src/combos/`, and `COMBOS`, the table of them.
include!(concat!(env!("OUT_DIR"), "/combos.rs"));

/// Every card Vellum implements: those written in files, which [`CardTable::cards`] lists and
/// tests and sweeps walk, and those complete from the card store, which have no file and which
/// [`CardTable::get`] finds by name (`vellum_card_build`'s `complete`).
pub static CARDS: CardTable =
    CardTable::of_parts_with_combos(SET_CARDS, SET_STORE_CARDS, COMBOS);

/// Every card file's hand-written scenarios (architecture §17.1), by name, in the order of
/// [`CARDS`]. Files without scenarios have an empty slice.
///
/// They are gathered from the set crates' tables when first asked for, as [`CARDS`]' cards
/// are. Gathering them in a static made the compiler read every scenario of every set crate
/// while it checked this crate, on one thread after the set crates had finished: 11 of the 14
/// CPU-seconds of this crate's check at 50,000 cards (the scale rehearsal, `just scale`). Only
/// tests and tools build scenarios, so the app never pays for gathering them.
#[cfg(feature = "scenarios")]
pub fn scenarios() -> &'static [(&'static str, &'static [vellum_scenario::Scenario])] {
    static GATHERED: std::sync::OnceLock<Vec<(&str, &[vellum_scenario::Scenario])>> =
        std::sync::OnceLock::new();
    GATHERED.get_or_init(|| {
        SET_SCENARIOS
            .iter()
            .flat_map(|part| part.iter().copied())
            .collect()
    })
}

/// The written cases of a card selected by a corpus tool, such as `vellum_scenario run --card`.
/// Focused tests declare their own cases or use the rules library.
#[cfg(feature = "scenarios")]
pub fn written_scenarios_for(card: &str) -> &'static [vellum_scenario::Scenario] {
    SET_SCENARIOS
        .iter()
        .flat_map(|part| part.iter())
        .find_map(|&(name, scenarios)| (name == card).then_some(scenarios))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;

/// Every ability, granted ability and casting option of the cards and their tokens, each
/// named for a report and with the address `vellum_engine::coverage` records it by: what a
/// game can exercise (architecture §17.3).
pub fn parts() -> Vec<(String, usize)> {
    use vellum_engine::coverage::address;

    let mut defs: Vec<&'static CardDef> = Vec::new();
    for &def in CARDS.cards() {
        for &d in std::iter::once(&def).chain(def.tokens) {
            if !defs.iter().any(|&known| std::ptr::eq(known, d)) {
                defs.push(d);
            }
        }
    }
    let mut parts = Vec::new();
    for def in defs {
        for (f, face) in def.faces.iter().enumerate() {
            let name = if f == 0 { def.name } else { face.name };
            for (i, a) in face.abilities.iter().enumerate() {
                // A keyword that lets a card be one of two commanders works before a Commander
                // game begins and in no zone of a game of two (see CR 702.124a), so no game
                // can exercise it: the render tests cover what it says.
                if a.commander_keyword_of().is_some() {
                    continue;
                }
                parts.push((format!("{name}: ability {i} ({:?})", a.kind()), address(a)));
            }
            for (i, a) in face.grants.iter().enumerate() {
                let what = format!("{name}: granted ability {i} ({:?})", a.kind());
                parts.push((what, address(a)));
            }
            for (i, option) in face.casting.iter().enumerate() {
                let what = format!("{name}: casting option {i} ({option:?})");
                parts.push((what, address(option)));
            }
        }
    }
    parts
}
