//! Receipts for bug reports the Worker has answered finally (accepted or rejected), kept under
//! `<data>/telemetry/receipts/` so the report list can show when each was sent and the id the
//! Worker gave it, and so an accepted or rejected report is not uploaded again. A consent change
//! never deletes them.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::spool::write_atomically;

/// Whether the Worker accepted or rejected a bug report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptStatus {
    /// The Worker accepted the report and gave it an id.
    #[default]
    Accepted,
    /// The Worker refused the report with a final 4xx status; it is not tried again.
    Rejected,
}

/// One bug report the Worker has answered finally.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// Whether the Worker accepted or rejected it.
    #[serde(default)]
    pub status: ReceiptStatus,
    /// When the Worker answered, in milliseconds since the Unix epoch.
    pub accepted_unix_ms: u64,
    /// The id the Worker returned (empty when rejected).
    #[serde(default)]
    pub id: String,
    /// The HTTP status code when the Worker rejected the report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<u16>,
    /// The `report` header of the bundle's item, which names the report on this machine.
    #[serde(default)]
    pub report: Option<String>,
}

fn dir(data: &Path) -> PathBuf {
    data.join("telemetry").join("receipts")
}

/// Whether a receipt already exists for `report_id`.
#[must_use]
pub fn exists(data: &Path, report_id: &str) -> bool {
    dir(data).join(format!("{report_id}.json")).is_file()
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
