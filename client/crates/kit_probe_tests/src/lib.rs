//! Integration test crate for `kit_probe`.
//!
//! Keeping these tests in a separate package lets `[profile.test]` compile the test harnesses at
//! `opt-level = 0` while `libkit_probe` keeps the opt-level its callers run at.
