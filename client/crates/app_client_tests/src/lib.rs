//! Integration test crate for `app_client`.
//!
//! Keeping these tests in a separate package lets `[profile.test]` compile the test harnesses at
//! `opt-level = 0` while `libapp_client` stays at `opt-level = 2` for fast replay and test
//! execution.
