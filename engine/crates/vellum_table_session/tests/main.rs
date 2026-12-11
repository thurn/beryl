//! Every integration test of the table session in one test binary. Each file under `tests/` is
//! a module here rather than a binary of its own: each binary links the whole engine and every
//! card, so 13 of them made a one-line `vellum_rules` change relink 13 binaries, about 12 of the
//! 14 CPU seconds that rebuilding this package's tests then took.

mod prompt_common;
mod script_common;
// The table's deterministic action generator, compiled into this test as the table's own tests
// compile it. A Cargo feature that only this dev-dependency turned on made `cargo test` and the
// checks' `vellum_cli` build compile the table and everything above it twice.
#[allow(dead_code, reason = "each test uses part of the generator")]
#[path = "../../vellum_table/src/testing.rs"]
mod testing;

mod auto_tap;
mod flow;
mod flows;
mod host;
mod prompt;
mod publication;
mod script_cards;
mod script_history;
mod script_library;
mod scripted_game;
mod solo;
mod view;
mod write_failures;
