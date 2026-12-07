//! Integration test crate for `beryl_inspect`.
//!
//! Keeping these tests in a separate package lets `[profile.test]` compile the test harnesses at
//! `opt-level = 0` while `libberyl_inspect` stays at `opt-level = 2` for fast replay and test
//! execution.
