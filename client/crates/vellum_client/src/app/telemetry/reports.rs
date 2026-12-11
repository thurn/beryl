//! Queuing saved bug reports for the Worker.

use std::path::Path;

use super::Hooks;

/// The commit this build was made from, without the `-dirty` mark.
pub(super) fn build_commit() -> &'static str {
    let commit = env!("VELLUM_COMMIT");
    commit.strip_suffix("-dirty").unwrap_or(commit)
}

impl Hooks {
    /// Scans `folder` for completed bug reports without receipts and queues them for the Worker
    /// on the uploader thread, so no frame waits on disk reads or ZIP compression.
    pub fn queue_reports(&self, folder: &Path) {
        if let Some(telemetry) = &self.telemetry {
            let archiver = vellum_telemetry::bugs::Archiver {
                active: vellum_session::bugs::archive::active,
                write_one: vellum_session::bugs::archive::write_one,
            };
            telemetry.scan_reports(folder.to_path_buf(), self.commit.to_owned(), archiver);
        }
    }

    /// Queues bug reports under `commit` instead of the build's own, for a test that needs the
    /// reports of a release build. The integration tests call it too, so it is not `cfg(test)`.
    #[must_use]
    pub fn with_commit(mut self, commit: &'static str) -> Self {
        self.commit = commit;
        self
    }
}
