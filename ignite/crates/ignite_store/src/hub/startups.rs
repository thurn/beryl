//! Each family's start-up, measured by upkeep once an hour and kept in the metadata table.
//!
//! Measuring a family's start-up ([`super::checks::measure_startup`]) groups every result the
//! cache holds for the family by the command that stored it. For a family of 58,000 checks that
//! is over 6 million rows: 3.3 s with the database in memory, and up to 24 s on the loaded hub.
//! `GET /checks/stats`, `POST /results/store` and `POST /tips/costs` each measured it on every
//! request, so they answered slowly and some timed out. The estimate is fitted to a family's last
//! 200 commands, so an hour-old one is as good.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use ignite_core::time::Timestamp;

use super::checks::{Startup, measure_startup};
use super::meta;
use crate::Result;

/// The metadata key that holds [`Stored`].
const KEY: &str = "family_startups";

/// How long a measurement is used before upkeep measures again.
pub const EVERY_SECONDS: f64 = 3_600.0;

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    /// When the families were measured.
    at: String,
    families: BTreeMap<String, Startup>,
}

/// The start-up upkeep last measured for `family`, if it has measured the family.
pub fn stored(conn: &Connection, family: &str) -> Result<Option<Startup>> {
    let stored: Option<Stored> = meta::get(conn, KEY)?;
    Ok(stored.and_then(|stored| stored.families.get(family).copied()))
}

/// Measures every family's start-up and stores the measurements, unless they were measured less
/// than [`EVERY_SECONDS`] before `now`. Returns whether it measured. Each measurement is a read
/// of its own, outside any transaction, and only the store at the end writes.
pub fn refresh(conn: &Connection, now: Timestamp) -> Result<bool> {
    let stored: Option<Stored> = meta::get(conn, KEY)?;
    if let Some(at) = stored.and_then(|stored| Timestamp::parse(&stored.at).ok())
        && now.seconds_since(at) < EVERY_SECONDS
    {
        return Ok(false);
    }
    let mut select = conn.prepare("SELECT DISTINCT family FROM checks ORDER BY family")?;
    let families: Vec<String> = select
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    drop(select);
    let mut measured = BTreeMap::new();
    for family in families {
        let startup = measure_startup(conn, &family)?;
        measured.insert(family, startup);
    }
    meta::put(
        conn,
        KEY,
        &Stored {
            at: now.to_string(),
            families: measured,
        },
    )?;
    Ok(true)
}

#[cfg(test)]
#[path = "startups_tests.rs"]
mod tests;
