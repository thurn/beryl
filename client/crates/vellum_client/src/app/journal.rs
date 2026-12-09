//! Starts the journal for a game the player plays: the panic hook that writes every panic to
//! it, the file it is written to in the player's logs folder, and the notice the player sees
//! when saving their data fails.

use std::sync::atomic::{AtomicBool, Ordering};

use app_client::{Failure, Input};
use vellum_host::Inbox;
use vellum_session::journal;
use vellum_shell::Dirs;

use crate::options::Options;

/// Makes `dirs` the process's folders, which opens the journal file in `dirs.logs`. Only a game
/// the player plays calls this, so that `--agent` and replay runs never write into the player's
/// folders.
pub fn open_player_dirs(dirs: &Dirs) {
    dirs.open();
    vellum_assets::cache_cap::set_cache_error_handler(|operation, path, error| {
        journal::warn(
            "image-cache",
            format!("could not {operation}"),
            serde_json::json!({ "path": path.display().to_string(), "error": error.to_string() }),
        );
    });
    super::sweep::start();
}

/// The folders a run of `options` keeps its data in: the ones `find` gives for a game the
/// player plays, and none for a game an agent plays or a resumed replay or table.
pub fn folders_for(options: &Options, find: impl FnOnce() -> Option<Dirs>) -> Option<Dirs> {
    if options.agent.is_some() || options.replay.is_some() || options.table.is_some() {
        return None;
    }
    find()
}

/// The lock on the data folder of this run, held until the process ends.
static LOCK: std::sync::OnceLock<vellum_shell::InstanceLock> = std::sync::OnceLock::new();

/// Another instance of the app is running on the data folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlreadyRunning;

/// Takes the exclusive lock on the data folder that `find` gives, for a run of `options` that
/// keeps its data there. A game an agent plays, a resumed replay or table and a fixture use no
/// data folder, and a phone has one app, so none of them take it.
///
/// # Errors
/// [`AlreadyRunning`] when another instance holds the folder's lock.
pub fn claim_data_folder(
    options: &Options,
    find: impl FnOnce() -> Option<Dirs>,
) -> Result<(), AlreadyRunning> {
    #[cfg(feature = "tools")]
    if options.fixture.is_some() {
        return Ok(());
    }
    if cfg!(any(target_os = "ios", target_os = "android")) {
        return Ok(());
    }
    let Some(dirs) = folders_for(options, find) else {
        return Ok(());
    };
    let lock = vellum_shell::InstanceLock::acquire(&dirs.data).map_err(|_| AlreadyRunning)?;
    let _ = LOCK.set(lock);
    Ok(())
}

/// Makes every failed write of the player's data (`journal::write_failed`) show the notice that
/// saving failed, by sending `Input::Failure(Failure::SaveFailed)` to `inbox`. Only the first
/// failure sends it, so the player sees one notice however many writes fail; the journal still
/// gets every one. A test that fails a write calls this to see the notice the app would show.
pub fn report_write_failures(inbox: Inbox) {
    let reported = AtomicBool::new(false);
    journal::on_write_failed(Box::new(move |kind| {
        super::telemetry::write_failed(kind);
        if !reported.swap(true, Ordering::Relaxed) {
            inbox.send(Input::Failure(Failure::SaveFailed));
        }
    }));
}
