//! Progress for a long command run under `ignite run --hang-limit`. Ignite names a file in
//! `IGNITE_PROGRESS_FILE` and counts the run as stuck when the line in it stays the same for 30
//! minutes, so a match or a suite of several hours writes a line after each pair, game or entry.
//! Outside Ignite the variable is unset and nothing is written.

use std::sync::Mutex;

/// The environment variable that names the progress file.
const PROGRESS_ENV: &str = "IGNITE_PROGRESS_FILE";

/// Replaces the progress file's contents with `line`, if Ignite asked for progress. A failed
/// write is ignored: progress only keeps the run from looking stuck.
pub fn report(line: &str) {
    // Worker threads report at once; the lock keeps one line whole in the file.
    static WRITING: Mutex<()> = Mutex::new(());
    let Some(path) = std::env::var_os(PROGRESS_ENV) else {
        return;
    };
    let _held = WRITING.lock();
    let _ = std::fs::write(path, format!("{line}\n"));
}
