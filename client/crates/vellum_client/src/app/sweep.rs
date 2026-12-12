//! Removes old encoder versions, interrupted cache writes and frame logs older than two weeks.
//! Without it a new encoder version leaves the previous `faces/v<n>` folder for ever and the
//! frame logs of every run pile up on a player's disk.

use std::fs;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use vellum_host::Scans;
use vellum_session::journal;

/// A frame log older than this is removed.
const FRAME_LOG_AGE: Duration = Duration::from_hours(14 * 24);

/// The sweep threads that `start` began and `join` has not yet waited for.
static RUNNING: Mutex<Vec<vellum_host::Handle<()>>> = Mutex::new(Vec::new());

/// Runs [`sweep`] on a worker thread over the app's own folders, so that start is not held up.
/// `join` waits for it, so that closing the client leaves no thread of its own running.
pub(super) fn start() {
    let scans = Scans::app();
    let frames = crate::places::frames_dir();
    let thread = vellum_host::spawn_named("sweep", move || {
        let removed = sweep(&scans, &frames, SystemTime::now());
        if removed > 0 {
            journal::info(
                "sweep",
                format!("removed {removed} leftover files or folders"),
                serde_json::json!({ "removed": removed }),
            );
        }
    });
    RUNNING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(thread);
}

/// Waits for every sweep thread that `start` began. Closing the client calls it: the sweep
/// reads the app's cache folders, so on a loaded machine it can still be running when the
/// client's other workers have stopped, and a host that then replaces the client, or a test
/// that lists the running threads, would find it.
pub(super) fn join() {
    let running = std::mem::take(&mut *RUNNING.lock().unwrap_or_else(PoisonError::into_inner));
    for thread in running {
        let _ = thread.join();
    }
}

/// Removes, as of `now`:
///
/// - every `faces/v<n>` folder except the current encoder's;
/// - temporary files older than a day in the scan cache and the face cache;
/// - files in `frames_dir` older than fourteen days.
///
/// Returns how many files and folders it removed. A failure to remove one is skipped, and
/// the next start tries it again.
pub fn sweep(scans: &Scans, frames_dir: &Path, now: SystemTime) -> usize {
    vellum_art::remove_leftovers(&scans.art, now)
        + vellum_assets::remove_leftovers(&scans.faces, now)
        + remove_old_frame_logs(frames_dir, now)
}

fn remove_old_frame_logs(dir: &Path, now: SystemTime) -> usize {
    if !fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.is_dir()) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| {
            let name = entry.file_name();
            name.to_str()
                .and_then(|name| name.strip_suffix(".jsonl"))
                .and_then(|stem| stem.split_once('-'))
                .is_some_and(|(started, pid)| {
                    started.parse::<u64>().is_ok() && pid.parse::<u32>().is_ok()
                })
        })
        .filter(|entry| {
            entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| {
                    now.duration_since(modified)
                        .is_ok_and(|old| old >= FRAME_LOG_AGE)
                })
        })
        .filter(|entry| fs::remove_file(entry.path()).is_ok())
        .count()
}
