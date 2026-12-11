//! Integration test crate for `game_play`.
//!
//! Keeping these tests in a separate package lets `[profile.test]` compile the test harnesses at
//! `opt-level = 0` while `libgame_play` keeps the opt-level its callers run at.
