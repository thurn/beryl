//! Local ticket filing for reports submitted from a project checkout.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use serde_json::json;
use vellum_threads::{Handle, spawn_named};

use crate::journal;

/// The stdout line for a completed filing attempt, followed by the report ID and outcome.
pub const FINISHED: &str = "vellum: bug report filing finished";

/// The filing threads started and not yet joined ([`wait`]).
static FILINGS: Mutex<Vec<Handle<()>>> = Mutex::new(Vec::new());

/// The name of each filing thread.
pub const THREAD: &str = "bug report filing";

/// Queues a saved report for local filing, on a thread of its own that [`wait`] joins. The saved
/// report remains available if filing fails.
pub fn enqueue(root: &Path, id: &str, bundled: Option<(&'static str, &'static str, &'static str)>) {
    let (repo, uv, tool_path) = match (std::env::var_os("VELLUM_FILE_BUGS"), bundled) {
        (Some(repo), _) => (repo, "uv", None),
        (None, Some((repo, uv, path))) => (OsString::from(repo), uv, Some(path)),
        (None, None) => return,
    };
    let root = root.to_owned();
    let id = id.to_owned();
    let thread = spawn_named(THREAD, move || {
        if let Err(error) = file(&repo, uv, tool_path, &root, &id) {
            journal::warn(
                "bugs",
                format!("local filing failed: {error}"),
                json!({ "id": id }),
            );
            // The CLI spec server has no journal open by default.
            if journal::path().is_none() {
                eprintln!("bugs: {id}: local filing failed: {error}");
            }
            println!("{FINISHED} {id} failed: {error:?}");
        } else {
            println!("{FINISHED} {id} ok");
        }
    });
    let mut filings = FILINGS.lock().unwrap_or_else(PoisonError::into_inner);
    filings.retain(|filing| !filing.is_finished());
    filings.push(thread);
}

/// Waits for every filing [`enqueue`] started to finish: what a client does as it closes, so
/// that no thread of its library runs after it.
pub fn wait() {
    let filings = std::mem::take(&mut *FILINGS.lock().unwrap_or_else(PoisonError::into_inner));
    for filing in filings {
        // A panic in a filing thread has been printed, and leaves the saved report as it was.
        let _ = filing.join();
    }
}

fn file(
    repo: &OsStr,
    uv: &str,
    tool_path: Option<&str>,
    root: &Path,
    id: &str,
) -> std::io::Result<()> {
    let root = std::path::absolute(root)?;
    let run = |program: &str| {
        let mut command = std::process::Command::new(program);
        if let Some(path) = tool_path {
            command.env("PATH", path);
        }
        command
            .current_dir(repo)
            .env("VELLUM_BUGS", &root)
            .args([
                "run",
                "--quiet",
                "--no-sync",
                "--project",
                "tools",
                "vl",
                "bugs",
                "file",
                "--",
                id,
            ])
            .output()
    };
    let output = match run(uv) {
        // Windows Command looks for uv.exe under the bare name. Try the batch shim explicitly.
        Err(error)
            if cfg!(windows) && uv == "uv" && error.kind() == std::io::ErrorKind::NotFound =>
        {
            run("uv.cmd")
        }
        result => result,
    }?;
    if !output.status.success() {
        return Err(std::io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    Ok(())
}
