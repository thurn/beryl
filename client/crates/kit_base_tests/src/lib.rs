//! Integration test crate for `kit_base`.
//!
//! Keeping these tests in a separate package lets `[profile.test]` compile the test harnesses at
//! `opt-level = 0` while `libkit_base` keeps the opt-level its callers run at.
