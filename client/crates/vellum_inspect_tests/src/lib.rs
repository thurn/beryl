//! Integration test crate for `vellum_inspect`.
//!
//! Keeping these tests in a separate package lets `[profile.test]` compile the test harnesses at
//! `opt-level = 0` while `libvellum_inspect` stays at `opt-level = 2` for fast replay and test
//! execution.
