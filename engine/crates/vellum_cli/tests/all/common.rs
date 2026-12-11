//! The catalog every test in this binary plays with.

use vellum_cli::Catalog;

/// The catalog of every implemented card.
pub static TEST: Catalog = Catalog {
    cards: &vellum_cards::CARDS,
    scenarios: vellum_cards::scenarios,
    library_scenarios: || vellum_cards::library::by_card().collect(),
    derived_scenarios: |def| vellum_cards::derive::for_card(def).scenarios,
    fuzz_deck_from: vellum_cards::decks::fuzz_deck_from,
    keystone_family: vellum_cards::decks::keystone_family,
    combos: vellum_cards::COMBOS,
};
