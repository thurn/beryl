//! Removes what earlier runs left in the app's folders: faces of old encoder versions, the
//! temporary files of writes that a crash cut short, and frame logs older than two weeks.
//! Without it a new encoder version leaves the previous `faces/v<n>` folder for ever and the
//! frame logs of every run pile up on a player's disk.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use beryl_host::Scans;
use beryl_session::journal;

/// A frame log older than this is removed.
const FRAME_LOG_AGE: Duration = Duration::from_hours(14 * 24);

/// Runs [`sweep`] on a worker thread over the app's own folders, so that start is not held up.
pub(super) fn start(dirs: &beryl_shell::Dirs) {
    let scans = Scans::app();
    let replays = dirs.data.join("replays");
    let data = dirs.data.clone();
    let frames = crate::places::frames_dir();
    beryl_host::spawn_named("sweep", move || {
        let removed = sweep(&scans, &data, &replays, &frames, SystemTime::now());
        if removed > 0 {
            journal::info(
                "sweep",
                format!("removed {removed} leftover files or folders"),
                serde_json::json!({ "removed": removed }),
            );
        }
    });
}

/// Removes, as of `now`:
///
/// - every `faces/v<n>` folder except the current encoder's;
/// - temporary files (extension `part`, `partial` or `part-<pid>-<thread>`) older than a day in
///   the scan cache, the face cache, `replays_dir` and `data_dir`;
/// - files in `frames_dir` older than fourteen days.
///
/// A `.json` replay and the `unreadable` folder in `replays_dir` are never touched. Returns how
/// many files and folders it removed. A failure to remove one is skipped, and the next start
/// tries it again.
pub fn sweep(
    scans: &Scans,
    data_dir: &Path,
    replays_dir: &Path,
    frames_dir: &Path,
    now: SystemTime,
) -> usize {
    beryl_art::remove_leftovers(&scans.art, now)
        + beryl_assets::remove_leftovers(&scans.faces, now)
        + remove_temporaries(replays_dir, now)
        + remove_temporaries(data_dir, now)
        + remove_old(frames_dir, now, FRAME_LOG_AGE, |_| true)
}

/// Removes the temporary files directly in `dir` that are older than a day.
fn remove_temporaries(dir: &Path, now: SystemTime) -> usize {
    remove_old(dir, now, beryl_art::LEFTOVER_AGE, |path| {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                extension == "part" || extension == "partial" || extension.starts_with("part-")
            })
    })
}

/// Removes the files directly in `dir` that `wanted` accepts and that are at least `age` old.
/// Folders are left alone.
fn remove_old(dir: &Path, now: SystemTime, age: Duration, wanted: impl Fn(&Path) -> bool) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| wanted(&entry.path()))
        .filter(|entry| {
            entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| now.duration_since(modified).is_ok_and(|old| old >= age))
        })
        .filter(|entry| fs::remove_file(entry.path()).is_ok())
        .count()
}
