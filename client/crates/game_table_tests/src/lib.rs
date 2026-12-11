//! Integration test crate for `game_table`.
//!
//! Keeping these tests in a separate package lets `[profile.test]` compile the test harnesses at
//! `opt-level = 0` while `libgame_table` keeps the opt-level its callers run at.
