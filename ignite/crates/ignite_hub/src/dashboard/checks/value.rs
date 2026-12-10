//! The Checks page's "Which checks catch bugs for what they cost?" section: each family's CPU against the bugs it caught, on log scales.
// Every section's `part` has the same signature, so the page can dispatch to them by name; a
// section reads only the window's fields, which clippy would rather it borrowed.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]

use rusqlite::Connection;

use ignite_core::time::Timestamp;

use super::Window;
use crate::dashboard::components as c;
use crate::dashboard::data::ReadError;

/// The section's fragment, served at `/checks/part/<section>`, for the days in `window`.
pub fn part(_conn: &Connection, _window: Window, _now: Timestamp) -> Result<String, ReadError> {
    Ok(c::empty("This section isn't built yet."))
}
