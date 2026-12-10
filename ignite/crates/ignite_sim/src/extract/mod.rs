//! The simulator's `extract` part: reads the hub database, read-only and through indexed columns
//! only, and writes a snapshot of one window (see `crate::snapshot` for each table's source).
//!
//! Assumptions: none yet. The contract stub returns an empty snapshot.

use std::path::PathBuf;

use ignite_core::time::Timestamp;

use crate::scenario::Classify;
use crate::snapshot::{Snapshot, SnapshotError};

/// What to extract.
#[derive(Clone, Debug)]
pub struct ExtractArgs {
    /// The hub database, opened with `?mode=ro`.
    pub hub: PathBuf,
    /// The repository checkout, for the configuration files at the window's ends.
    pub repo: PathBuf,
    pub warmup_from: Timestamp,
    pub from: Timestamp,
    pub to: Timestamp,
    /// The rules that mark a ticket as product work.
    pub classify: Classify,
}

/// Reads the window `args` names from the hub.
pub fn extract(_args: &ExtractArgs) -> Result<Snapshot, SnapshotError> {
    Ok(Snapshot::default())
}
