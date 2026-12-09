//! The keystone families: the groups of cards the fuzzers and the present-cost gate play
//! together. Each family is one file, `families/<name>.toml` in this crate, and the build script
//! generates every list of them from that directory (`vellum_card_build::families`, whose
//! module comment lists a file's keys). Adding a family is adding its file.

use crate::names;

// `KEYSTONE_FAMILIES`: the keystone cards (`docs/engine-architecture.md`, "The keystone
// cards") by family, each a name and the keystones and partners played together in it, sorted
// by name. The names match the present-cost benchmarks where those exist. Random and agent
// games deal fuzz decks from one family's cards and the basic lands
// (`vellum_cards::decks::fuzz_deck_from`), so that the cards of a family meet each other far
// more often than in decks drawn from every card. Also the `keystone_family_tests!` and
// `present_cost_families!` callbacks, which list the families with a fuzz test of their own
// and those with a present-cost benchmark.
include!(concat!(env!("OUT_DIR"), "/families.rs"));
