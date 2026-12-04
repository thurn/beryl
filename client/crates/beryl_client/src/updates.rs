//! Starting the updater (`beryl_update::Updater`) when a desktop host runs the library as the
//! whole desktop app. It polls for a newer version and downloads it into the update folder,
//! where the host finds it at the next swap.
//!
//! The update host and the manifest key are only the constants compiled into this build: no
//! environment variable overrides them, so a build whose constants are empty never polls.

use std::path::Path;

use beryl_update::fetch::Ureq;
use beryl_update::{Config, Layout, Updater};

use crate::ffi::BERYL_INTERFACE_MAJOR;

/// The updater for a desktop host whose data folder is `data_dir` (or the installed app's when
/// the host named none, as the host itself chooses) and whose running version's files are in
/// `version_dir`. `None` when this build has no update host or key, or the platform has no
/// updates.
pub(crate) fn start(data_dir: Option<&Path>, version_dir: Option<&Path>) -> Option<Updater> {
    let base = match data_dir {
        Some(dir) => dir.to_owned(),
        None => beryl_update::installed_base()?,
    };
    let sha = env!("BERYL_COMMIT");
    let config = Config::compiled(
        Layout::new(&base),
        sha,
        running_serial(version_dir),
        BERYL_INTERFACE_MAJOR,
    )?;
    Some(Updater::start(
        config,
        Box::new(Ureq::new(sha)),
        beryl_host::utility_thread,
    ))
}

/// The manifest serial of the running version: the one in its folder's `manifest.json`, or
/// zero when the host named no folder or its manifest cannot be read. The updater also takes
/// the serial in `current.json`, whichever is higher.
fn running_serial(version_dir: Option<&Path>) -> u64 {
    version_dir
        .and_then(|dir| std::fs::read(dir.join(beryl_update::paths::MANIFEST)).ok())
        .and_then(|bytes| beryl_update::manifest::parse(&bytes).ok())
        .map_or(0, |manifest| manifest.serial)
}
