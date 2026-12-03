//! The version the hub reports for a release that changes none of its code.
//!
//! Every daemon follows the version the hub reports in its heartbeat replies, so the hub has to
//! report each new release. A release that changes none of the code the hub's process runs does
//! not restart the hub's login service. The daemon on the hub's machine writes the release's
//! commit to [`FILE`] in the hub's directory instead ([`ask`]), and each upkeep pass records it
//! as the hub's version ([`adopt`]). A hub that really restarts deletes the file before it
//! records its own version ([`forget`]), so a file left from before cannot set an older version.

use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};

use ignite_core::ids::Commit;
use ignite_store::{Result, StoreError};

use crate::routes::dispatch::{HUB_VERSION, set_hub_version};

/// The file in the hub's directory that holds the commit the hub should report.
pub const FILE: &str = "adopted-version";

/// The file [`FILE`] in the hub's directory `dir`.
pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// Asks the hub whose directory is `dir` to report `version`. The commit is written to a
/// temporary file that then replaces [`FILE`], so the hub never reads half of it.
pub fn ask(dir: &Path, version: &Commit) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    std::fs::write(&temporary, version.as_str())?;
    std::fs::rename(&temporary, path(dir))
}

/// Deletes [`FILE`] from the hub's directory `dir`, when a hub starts on its own build.
pub fn forget(dir: &Path) -> io::Result<()> {
    match std::fs::remove_file(path(dir)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Records the commit in `dir`'s [`FILE`] as the hub's version when it differs from the one
/// stored. Returns the commit it recorded, or `None` when there is no file or it names the stored
/// version.
pub fn adopt(conn: &Connection, dir: &Path) -> Result<Option<String>> {
    let text = match std::fs::read_to_string(path(dir)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(StoreError::Invalid(format!(
                "reading {}: {error}",
                path(dir).display()
            )));
        }
    };
    let wanted = Commit::new(text.trim()).map_err(|error| {
        StoreError::Invalid(format!("{} holds {text:?}: {error}", path(dir).display()))
    })?;
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [HUB_VERSION],
            |row| row.get(0),
        )
        .optional()?;
    if stored.as_deref() == Some(wanted.as_str()) {
        return Ok(None);
    }
    set_hub_version(conn, wanted.as_str())?;
    Ok(Some(wanted.as_str().to_owned()))
}
