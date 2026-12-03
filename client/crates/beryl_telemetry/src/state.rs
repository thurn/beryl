//! A small file, `<data>/telemetry/state.json`, of counts that outlive one run: the minutes of
//! matches played, in tenths, and the crash reports written on each day, for the daily limit.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::spool::write_atomically;

/// The counts kept across runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Tenths of a minute of matches played on this install.
    pub match_tenths: u64,
    /// Crash items written to the spool, by UTC day as `YYYY-MM-DD` ([`day`]). Only today's
    /// count is kept.
    pub crashes: BTreeMap<String, u32>,
}

impl State {
    /// The state saved under the data folder `data`, or the default when the file is missing
    /// or cannot be read.
    #[must_use]
    pub fn load(data: &Path) -> Self {
        std::fs::read(file(data))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Saves the state under the data folder `data`, replacing the file whole.
    pub fn save(&self, data: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        write_atomically(&file(data), &bytes)
    }
}

fn file(data: &Path) -> PathBuf {
    data.join("telemetry").join("state.json")
}

/// The UTC day `YYYY-MM-DD` of `unix_ms`, by Howard Hinnant's `civil_from_days`.
#[must_use]
pub fn day(unix_ms: u64) -> String {
    let days = i64::try_from(unix_ms / 86_400_000).unwrap_or(i64::MAX / 2);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_utc_dates() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(1_767_225_600_000), "2026-01-01");
        assert_eq!(day(1_767_225_599_999), "2025-12-31");
        assert_eq!(day(951_782_400_000), "2000-02-29");
    }
}
