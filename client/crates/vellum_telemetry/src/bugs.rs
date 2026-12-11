//! Bundling and queueing bug reports for the intake Worker.
//!
//! [`queue_reports`] scans a bugs folder for completed report folders (skipping `done/` and
//! hidden folders) that have no receipt and are not already waiting in the spool. For each one,
//! it copies the report's known files into a temporary folder, scrubs the text files with
//! [`Scrubber::scrub`] (leaving screenshots as the player framed them), writes the version 2 ZIP
//! bundle, and spools a [`Kind::Bundle`] item.
//!
//! Callers that already link `vellum_session` (such as `vellum_client`) pass
//! `vellum_session::bugs::archive::active` and `archive::write_one` via [`Archiver`], so this
//! crate stays free of engine dependencies.
//!
//! A bug report is sent on purpose, so it is queued and sent whatever the consent switches say,
//! as long as the Worker has a destination URL. A development build, stamped with
//! [`DEVELOPMENT_COMMIT`], queues none: it shares the installed app's bugs folder but not
//! always its receipts, so it sent reports the installed app had already sent, and each upload
//! became another ticket. A report written in a development build is sent by the installed app.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde_json::json;
use vellum_shell::Scrubber;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::{Headers, Inner, Kind, Level, Telemetry, receipt};

/// The bundle format version every writer writes.
const VERSION: u32 = 2;

/// The commit stamp of a development build: `client/.cargo/config.toml` gives it to every build
/// whose caller does not set `VELLUM_COMMIT`, as the release build does.
pub const DEVELOPMENT_COMMIT: &str = "0000000000000000000000000000000000000000";

/// The text files in a bug report folder that are scrubbed before bundling.
const SCRUBBED_FILES: &[&str] = &[
    "report.md",
    "journal.jsonl",
    "tree.txt",
    "ui.json",
    "frames.jsonl",
    "table.jsonl",
];

/// Other known files in a bug report folder that are included without changing.
const VERBATIM_FILES: &[&str] = &[
    "screenshot.png",
    "window.png",
    "replay.json",
    "searches.json",
    "view.json",
    "fixture.json",
];

/// Lists completed report folders and writes a version 2 ZIP bundle for one folder.
#[derive(Clone, Copy)]
pub struct Archiver {
    /// Completed report folders at the root, excluding `done/` and hidden folders.
    pub active: fn(&Path) -> io::Result<Vec<PathBuf>>,
    /// Writes a version 2 ZIP bundle of `folder` at `destination`.
    pub write_one: fn(&Path, &Path) -> io::Result<()>,
}

impl Default for Archiver {
    fn default() -> Self {
        Self {
            active: default_active,
            write_one: default_write_one,
        }
    }
}

/// Scans `folder` for completed bug reports that have no receipt and are not already queued,
/// scrubs their text files with this machine's [`Scrubber`], bundles each into a version 2 ZIP,
/// and spools it for the Worker with `commit` (and the install id when one exists). Returns how
/// many reports were queued, which is none when `commit` is [`DEVELOPMENT_COMMIT`].
#[must_use]
pub fn queue_reports(telemetry: &Telemetry, folder: &Path, commit: &str) -> usize {
    let scrubber = Scrubber::for_machine(telemetry.data());
    queue_reports_with(telemetry, folder, commit, &scrubber)
}

/// [`queue_reports`], scrubbing with `scrubber`.
#[must_use]
pub fn queue_reports_with(
    telemetry: &Telemetry,
    folder: &Path,
    commit: &str,
    scrubber: &Scrubber,
) -> usize {
    queue_reports_inner(
        &telemetry.inner,
        folder,
        commit,
        scrubber,
        Archiver::default(),
        false,
    )
}

/// Scans `folder` and either writes each bundle directly to the spool (`direct == true`, when
/// already running on the uploader thread) or queues it through `inner.spool` (`direct == false`,
/// when called synchronously from a caller or test).
pub(crate) fn queue_reports_inner(
    inner: &Inner,
    folder: &Path,
    commit: &str,
    scrubber: &Scrubber,
    archiver: Archiver,
    direct: bool,
) -> usize {
    if !inner.urls.worker_on() || commit == DEVELOPMENT_COMMIT {
        return 0;
    }
    let folders = match (archiver.active)(folder) {
        Ok(folders) => folders,
        Err(error) => {
            (inner.journal)(
                Level::Warn,
                "the bugs folder could not be read for upload",
                json!({ "error": error.kind().to_string() }),
            );
            return 0;
        }
    };
    if folders.is_empty() {
        return 0;
    }
    let mut queued = already_queued(inner);
    let install = crate::lock(&inner.install_id).clone();
    let mut added = 0;
    for report_folder in folders {
        let Some(id) = report_folder.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if receipt::exists(&inner.data, id) || queued.contains(id) {
            continue;
        }
        let body = match bundle(&report_folder, id, scrubber, archiver) {
            Ok(body) => body,
            Err(error) => {
                (inner.journal)(
                    Level::Warn,
                    "a bug report could not be bundled for upload",
                    json!({ "report": id, "error": error.kind().to_string() }),
                );
                continue;
            }
        };
        let mut headers = Headers::new();
        headers.insert("commit".to_owned(), commit.to_owned());
        headers.insert("report".to_owned(), id.to_owned());
        if let Some(install) = &install {
            headers.insert("install".to_owned(), install.as_str().to_owned());
        }
        let spooled = if direct {
            inner.write(Kind::Bundle, &headers, &body);
            true
        } else {
            inner.spool(Kind::Bundle, headers, body)
        };
        if spooled {
            queued.insert(id.to_owned());
            added += 1;
        }
    }
    added
}

/// Report ids that are already waiting in the in-memory pending list or on disk in the spool.
fn already_queued(inner: &Inner) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    {
        let pending = crate::lock(&inner.pending);
        for (kind, headers, _) in &pending.items {
            if *kind == Kind::Bundle
                && let Some(id) = headers.get("report")
            {
                ids.insert(id.clone());
            }
        }
    }
    for entry in inner.spool.entries() {
        if entry.kind == Kind::Bundle
            && let Some(item) = inner.spool.read(&entry)
            && let Some(id) = item.headers.get("report")
        {
            ids.insert(id.clone());
        }
    }
    ids
}

/// Copies the known files of `folder` into a temporary directory named with a scrubbed report
/// id, scrubbing the text files with `scrubber` and leaving the screenshots and other files
/// unchanged, then writes a version 2 bundle through `archiver.write_one` and returns its ZIP
/// bytes.
fn bundle(folder: &Path, id: &str, scrubber: &Scrubber, archiver: Archiver) -> io::Result<Vec<u8>> {
    let temp = tempfile::tempdir()?;
    let bundled_id = scrub_report_id(id, scrubber);
    let staged = temp.path().join(&bundled_id);
    fs::create_dir(&staged)?;
    for name in SCRUBBED_FILES {
        let src = folder.join(name);
        match src.symlink_metadata() {
            Ok(meta) if meta.is_file() => {
                let bytes = fs::read(&src)?;
                let text = String::from_utf8_lossy(&bytes);
                fs::write(staged.join(name), scrubber.scrub(&text))?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && *name != "report.md" => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(io::Error::other(format!("invalid report file: {name}"))),
        }
    }
    for name in VERBATIM_FILES {
        let src = folder.join(name);
        match src.symlink_metadata() {
            Ok(meta) if meta.is_file() => {
                fs::copy(&src, staged.join(name))?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(io::Error::other(format!("invalid report file: {name}"))),
        }
    }
    let destination = temp.path().join(format!("{bundled_id}.zip"));
    (archiver.write_one)(&staged, &destination)?;
    fs::read(&destination)
}

/// Scrubs a report folder id (which ends with a slug of the report's title) so that the ZIP's
/// `manifest.json` and entry paths never carry a user name or host name from the description.
fn scrub_report_id(id: &str, scrubber: &Scrubber) -> String {
    let cleaned: String = scrubber
        .scrub(id)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "report".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Lists completed report folders at `root`, excluding `done/` and hidden or non-ID folders.
fn default_active(root: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut folders = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if entry.file_type()?.is_dir()
            && name != "done"
            && name
                .as_encoded_bytes()
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || *c == b'-')
            && entry.path().join("report.md").is_file()
        {
            folders.push(entry.path());
        }
    }
    folders.sort_unstable();
    Ok(folders)
}

/// Writes a version 2 ZIP bundle for `folder` at `destination`, matching
/// `vellum_session::bugs::archive::write_one`.
fn default_write_one(folder: &Path, destination: &Path) -> io::Result<()> {
    let id = folder
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("invalid report ID"))?;
    let mut zip = ZipWriter::new(File::create(destination)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for name in SCRUBBED_FILES.iter().chain(VERBATIM_FILES.iter()) {
        let path = folder.join(name);
        match path.symlink_metadata() {
            Ok(meta) if meta.is_file() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound && *name != "report.md" => {
                continue;
            }
            Err(error) => return Err(error),
            Ok(_) => return Err(io::Error::other(format!("invalid report file: {name}"))),
        }
        zip.start_file(format!("reports/{id}/{name}"), options)?;
        io::copy(&mut File::open(path)?, &mut zip)?;
    }
    zip.start_file("manifest.json", options)?;
    zip.write_all(&serde_json::to_vec(&json!({
        "format": "vellum-bug-reports",
        "version": VERSION,
        "reports": [id],
    }))?)?;
    zip.finish()?;
    Ok(())
}
