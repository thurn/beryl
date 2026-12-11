//! Every integration test of the card library in one test binary. Each file under `tests/` is a
//! module here rather than a binary of its own: each binary links the whole engine and every
//! card, so 7 of them made a one-line `vellum_rules` change relink 7 binaries.


mod commander_decks;
mod exhaust;
mod land_types;
mod million_tokens;
mod prompts;
mod shared_zones;
mod sourceless;
