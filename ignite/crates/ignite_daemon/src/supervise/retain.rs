//! How long run directories, which hold each command's whole output, are kept.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{COLLECTED, OUTPUT, SupervisedLauncher};

/// Seconds a collected run's directory is kept: a day, and 14 days for a run marked with
/// [`keep`] (see "Reporting results" in `docs/ignite.md`).
pub const KEEP_S: u64 = 24 * 60 * 60;
pub const KEEP_JUDGED_S: u64 = 14 * KEEP_S;

/// Bytes that collected runs may hold together after the age pass of [`SupervisedLauncher::prune`].
/// The `client-interface` family's list command writes about 100 MB of output per run and every
/// landing runs it, so a day of runs filled an 80 GB volume; the age limit alone bounds nothing.
pub const RUNS_BUDGET: u64 = 4 * 1024 * 1024 * 1024;

/// How often [`SupervisedLauncher::run`] deletes old run directories.
const PRUNE_EVERY_S: u64 = 60 * 60;

/// The extension of the marker that keeps a run's output for [`KEEP_JUDGED_S`].
const KEEP: &str = "keep";

/// Marks the run whose whole output is the file `output` as failed, flaky or incomplete, so
/// [`SupervisedLauncher::prune`] keeps it for [`KEEP_JUDGED_S`]. The marker sits beside the
/// output, so this works for any launcher's output file.
pub fn keep(output: &Path) -> io::Result<()> {
    if output.as_os_str().is_empty() {
        return Ok(());
    }
    File::create(output.with_extension(KEEP)).map(drop)
}

impl SupervisedLauncher {
    /// Deletes the directories of collected runs older than [`KEEP_S`], or [`KEEP_JUDGED_S`] for
    /// a run marked with [`keep`]. A run's age counts from its collection. If the remaining
    /// collected runs hold more than [`RUNS_BUDGET`] bytes of output, deletes the oldest runs
    /// without a marker, then the oldest marked ones, until they fit. Returns how many were
    /// deleted. Runs nobody has collected are never deleted.
    pub fn prune(&self, now: SystemTime) -> usize {
        self.prune_to(now, RUNS_BUDGET)
    }

    pub(crate) fn prune_to(&self, now: SystemTime, budget: u64) -> usize {
        let Ok(entries) = fs::read_dir(&self.runs) else {
            return 0;
        };
        let mut deleted = 0;
        // Collected runs that survive the age pass: (marked, collected at, bytes, directory).
        let mut kept = Vec::new();
        for dir in entries.filter_map(Result::ok).map(|entry| entry.path()) {
            let Ok(collected) = fs::metadata(dir.join(COLLECTED)).and_then(|m| m.modified()) else {
                continue;
            };
            let age = now.duration_since(collected).unwrap_or_default().as_secs();
            let marked = dir.join(OUTPUT).with_extension(KEEP).exists();
            let limit = if marked { KEEP_JUDGED_S } else { KEEP_S };
            if age > limit {
                if fs::remove_dir_all(&dir).is_ok() {
                    deleted += 1;
                }
                continue;
            }
            let bytes = fs::metadata(dir.join(OUTPUT)).map_or(0, |m| m.len());
            kept.push((marked, collected, bytes, dir));
        }
        let mut total: u64 = kept.iter().map(|run| run.2).sum();
        // Unmarked runs sort first, and the oldest first within each group.
        kept.sort();
        for (_, _, bytes, dir) in kept {
            if total <= budget {
                break;
            }
            if fs::remove_dir_all(&dir).is_ok() {
                total = total.saturating_sub(bytes);
                deleted += 1;
            }
        }
        deleted
    }

    /// Runs [`Self::prune`] when it has not run for [`PRUNE_EVERY_S`].
    pub(super) fn prune_now_and_then(&self) {
        let now = SystemTime::now();
        let seconds = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let last = self.pruned.load(Ordering::Relaxed);
        if seconds.saturating_sub(last) >= PRUNE_EVERY_S
            && self
                .pruned
                .compare_exchange(last, seconds, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            self.prune(now);
        }
    }
}
