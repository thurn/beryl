//! What upkeep does when the hub's volume has too little space for the hourly snapshot
//! ([`super::backup`]).
//!
//! The snapshot's space check trips hours before SQLite runs out of room: it needs the kept
//! tables twice over plus 4 GiB for live writes. On 2026-12-11 the check failed for hours, and
//! upkeep only logged it, while the hub's data kept growing until every write failed with
//! `database or disk is full`. Now each pass that finds the shortfall also
//!
//! - gives the database's free pages back to the filesystem, up to 1 GiB a pass
//!   (`ignite_store::hub::compaction::release_many_free_pages`), which works once the file is in
//!   incremental auto-vacuum mode;
//! - deletes cached check results and efficiency rows on shorter retentions
//!   (`ignite_store::hub::results::SHORT_KEEP_DAYS` and
//!   `ignite_store::hub::metrics::SHORT_KEEP_DAYS`);
//! - deletes build artifacts older than [`ARTIFACT_KEEP_SECONDS`], except the newest of each
//!   kind (`crate::artifacts::ArtifactFiles::shed`);
//! - writes [`MARKER`] in the hub's directory, which `ignite doctor` on the hub's machine reports
//!   as a problem until a snapshot succeeds again and upkeep removes it.

use std::fs;
use std::io;
use std::path::Path;

use rusqlite::Connection;

use ignite_core::time::Timestamp;
use ignite_store::hub::{compaction, metrics, results};
use ignite_store::{Result, StoreError};

/// The file in the hub's directory that says the last snapshot was refused for space: the time
/// on its first line, the reason after it.
pub const MARKER: &str = "space-shortfall";

/// How many batches of free pages one pass gives back while short of space: 1 GiB at
/// 16 MiB a batch, each its own short write.
const RELEASE_BATCHES: u32 = 64;

/// Artifacts older than this, other than the newest of each kind, are deleted while short of
/// space.
pub const ARTIFACT_KEEP_SECONDS: f64 = 86_400.0;

/// A marker older than this was not written by a running hub's upkeep, which rewrites it every
/// pass while the shortfall lasts, so `ignite doctor` ignores it.
pub const MARKER_STALE_SECONDS: f64 = 3_600.0;

/// What one reclaiming pass freed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reclaimed {
    /// Bytes the database file gave back to the filesystem.
    pub released_bytes: u64,
    pub results_deleted: u64,
    pub metrics_deleted: usize,
    pub artifacts_deleted: Vec<String>,
}

/// Frees what it can on the hub's volume, as the module says. Every step runs even when one
/// before it fails, and the first error is returned after all have run.
pub fn reclaim(
    conn: &Connection,
    now: Timestamp,
    artifacts: Option<&crate::artifacts::ArtifactFiles>,
) -> Result<Reclaimed> {
    let mut reclaimed = Reclaimed::default();
    let mut first_error = None;
    let mut keep = |result: Result<()>| {
        if let Err(error) = result {
            first_error.get_or_insert(error);
        }
    };
    // Rows first, so that the pages they free are given back on the same pass.
    keep(
        results::prune_older_than(conn, now, results::SHORT_KEEP_DAYS)
            .map(|deleted| reclaimed.results_deleted = deleted),
    );
    keep(
        metrics::delete_older_than(conn, now, metrics::SHORT_KEEP_DAYS)
            .map(|deleted| reclaimed.metrics_deleted = deleted),
    );
    keep(
        compaction::release_many_free_pages(conn, RELEASE_BATCHES)
            .map(|bytes| reclaimed.released_bytes = bytes),
    );
    if let Some(files) = artifacts {
        keep(
            files
                .shed(now, ARTIFACT_KEEP_SECONDS)
                .map(|deleted| reclaimed.artifacts_deleted = deleted)
                .map_err(|e| StoreError::Invalid(format!("shedding build artifacts: {e}"))),
        );
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(reclaimed),
    }
}

/// Records in `hub_dir` that a snapshot was refused at `now` for `reason`.
pub fn mark(hub_dir: &Path, now: Timestamp, reason: &str) -> io::Result<()> {
    fs::write(hub_dir.join(MARKER), format!("{now}\n{reason}\n"))
}

/// Removes the record [`mark`] wrote, if there is one.
pub fn clear(hub_dir: &Path) -> io::Result<()> {
    match fs::remove_file(hub_dir.join(MARKER)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The reason in `hub_dir`'s marker, when a hub's upkeep wrote it less than
/// [`MARKER_STALE_SECONDS`] before `now`.
#[must_use]
pub fn shortfall(hub_dir: &Path, now: Timestamp) -> Option<String> {
    let text = fs::read_to_string(hub_dir.join(MARKER)).ok()?;
    let (at, reason) = text.split_once('\n')?;
    let at = Timestamp::parse(at).ok()?;
    (now.seconds_since(at) < MARKER_STALE_SECONDS).then(|| reason.trim().to_owned())
}
