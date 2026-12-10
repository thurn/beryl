//! The page of one check family, at `/checks/<family>`: its checks, where each runs, and what
//! they cost and caught over the window.
// The page takes the window by value like every section's `part`, and reads only its fields.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]

use rusqlite::Connection;

use ignite_core::time::Timestamp;

use super::Window;
use crate::dashboard::components as c;
use crate::dashboard::data::ReadError;

/// The body of the page of `family`, for the days in `window`.
pub fn part(
    _conn: &Connection,
    _family: &str,
    _window: Window,
    _now: Timestamp,
) -> Result<String, ReadError> {
    Ok(c::empty("This family's page isn't built yet."))
}
