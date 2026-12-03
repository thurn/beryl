//! A small file, `<data>/telemetry/state.json`, of counts that outlive one run: the minutes of
//! matches played, in tenths, and the crash reports sent on each day, for the daily limit.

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
    /// Crash reports sent, by day as `YYYY-MM-DD`.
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
