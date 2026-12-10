//! The Checks page's "Is anything blocking master?" section: whether anything holds `master`'s promotion now: how long it has been held, the tip being verified and the checks that hold it, with tip rounds by day and the week's headline figures.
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
