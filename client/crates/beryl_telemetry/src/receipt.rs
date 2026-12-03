//! Receipts for bug reports the Worker accepted, kept under `<data>/telemetry/receipts/` so the
//! report list can show when each was sent and the id the Worker gave it. A consent change never
//! deletes them.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::spool::write_atomically;

/// One accepted bug report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// When the Worker accepted it, in milliseconds since the Unix epoch.
    pub accepted_unix_ms: u64,
    /// The id the Worker returned.
    pub id: String,
    /// The `report` header of the bundle's item, which names the report on this machine.
    #[serde(default)]
    pub report: Option<String>,
}

fn dir(data: &Path) -> PathBuf {
    data.join("telemetry").join("receipts")
}

/// Saves a receipt as `<name>.json`.
pub(crate) fn save(data: &Path, name: &str, receipt: &Receipt) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(receipt).map_err(io::Error::other)?;
    write_atomically(&dir(data).join(format!("{name}.json")), &bytes)
}

/// Every receipt kept under the data folder `data`, oldest first.
#[must_use]
pub fn receipts(data: &Path) -> Vec<Receipt> {
    let Ok(read) = std::fs::read_dir(dir(data)) else {
        return Vec::new();
    };
    let mut receipts: Vec<Receipt> = read
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    receipts.sort_by_key(|r| r.accepted_unix_ms);
    receipts
}
