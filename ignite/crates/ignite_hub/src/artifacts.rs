//! The hub's build artifacts: one file per artifact in `artifacts/` beside the database, named
//! as uploaded (`ignite_core::protocol::artifacts`). Unlike attachments, artifacts have no rows:
//! the directory is the whole record, and a file's modification time says when it was uploaded.
//!
//! An artifact can be over a gigabyte, so an upload is streamed from the request into a
//! temporary file in the same directory and renamed into place, and a download is streamed from
//! the file. A reader never sees half a file. Upkeep ([`ArtifactFiles::tidy`]) keeps the newest
//! [`KEEP_PER_KIND`] artifacts of each kind and deletes temporary files an upload left behind.
//! With `[hub.mirror]` set, each stored artifact is also copied out by [`mirror`], and
//! `[hub] artifact_keep` caps how many of a kind a store keeps.

pub mod mirror;

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use ignite_core::config::MirrorConfig;
use ignite_core::protocol::artifacts::{Artifact, KEEP_PER_KIND, artifact_kind, filesystem_full};
use ignite_core::protocol::attachments::size_text;
use ignite_core::time::Timestamp;
use ignite_os::system::disk_free_bytes;

/// Numbers the temporary files of uploads in flight, so two at once never share one.
static UPLOADS: AtomicU64 = AtomicU64::new(0);

/// The prefix of an upload's temporary file. No artifact name starts with a dot.
const TEMPORARY: &str = ".upload-";

/// How old a temporary file must be before upkeep deletes it. An upload in flight writes to its
/// file continuously, so its modification time stays recent.
const ABANDONED_SECONDS: f64 = 3_600.0;

/// The directory of artifact files and the budget their total must stay under.
#[derive(Clone, Debug)]
pub struct ArtifactFiles {
    dir: PathBuf,
    budget: u64,
    measure_space: fn(&Path) -> io::Result<u64>,
    mirror: Option<mirror::Mirror>,
    /// How many artifacts of a kind to keep, by kind (`[hub] artifact_keep`).
    keep: BTreeMap<String, u32>,
}

/// Why an upload was not stored.
#[derive(Debug)]
pub enum Refused {
    /// The upload exceeds either the artifact budget or the filesystem's capacity.
    Full(String),
    /// The body ended before its `Content-Length`.
    Short {
        expected: u64,
        received: u64,
    },
    Io(io::Error),
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Refused {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
                Refused::Full(format!("artifact filesystem is full: {error}"))
            }
            _ => Refused::Io(error),
        }
    }
}

impl ArtifactFiles {
    pub fn new(dir: PathBuf, budget: u64) -> ArtifactFiles {
        ArtifactFiles {
            dir,
            budget,
            measure_space: disk_free_bytes,
            mirror: None,
            keep: BTreeMap::new(),
        }
    }

    /// Copies each stored artifact out with `config`'s command, run in `root`.
    #[must_use]
    pub fn with_mirror(mut self, config: &MirrorConfig, root: &Path) -> ArtifactFiles {
        self.mirror = Some(mirror::Mirror::new(config, root));
        self
    }

    /// Keeps only the newest `keep[kind]` artifacts of each kind it names, after each upload.
    #[must_use]
    pub fn with_keep(mut self, keep: BTreeMap<String, u32>) -> ArtifactFiles {
        self.keep = keep;
        self
    }

    /// Uses a supplied filesystem measurement, so tests can exercise a full volume.
    #[must_use]
    pub fn with_space_probe(mut self, measure: fn(&Path) -> io::Result<u64>) -> ArtifactFiles {
        self.measure_space = measure;
        self
    }

    /// Starts mirroring every artifact that has no marker, in the background, unless a run is
    /// in progress. Upkeep calls this on every pass, which retries a failed artifact.
    pub fn mirror_pending(&self) {
        if let Some(mirror) = &self.mirror {
            mirror.start(&self.dir);
        }
    }

    /// Blocks until the background mirror run, if any, has finished.
    pub fn wait_for_mirror(&self) {
        if let Some(mirror) = &self.mirror {
            mirror.wait();
        }
    }

    /// Deletes the file `name` and its mirror marker; a missing file is not an error.
    fn remove(&self, name: &str) -> io::Result<()> {
        for file in [name.to_owned(), mirror::marker(name)] {
            match fs::remove_file(self.dir.join(file)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// The artifacts of `kind` past the newest `keep` that `[hub] artifact_keep` allows, other
    /// than `except`, oldest last. Empty for a kind the setting does not name.
    fn past_keep(&self, kind: &str, keep: usize, except: &str) -> io::Result<Vec<String>> {
        if !self.keep.contains_key(kind) {
            return Ok(Vec::new());
        }
        let mut artifacts: Vec<Artifact> = self
            .list()?
            .into_iter()
            .filter(|artifact| artifact_kind(&artifact.name) == Some(kind))
            .filter(|artifact| artifact.name != except)
            .collect();
        artifacts.sort_by(|a, b| (b.modified, &b.name).cmp(&(a.modified, &a.name)));
        Ok(artifacts
            .into_iter()
            .skip(keep)
            .map(|artifact| artifact.name)
            .collect())
    }

    /// Deletes the oldest artifacts of `kind` past what `[hub] artifact_keep` allows.
    fn keep_newest(&self, kind: &str) -> io::Result<()> {
        let keep = self.keep.get(kind).map_or(0, |keep| *keep as usize);
        for name in self.past_keep(kind, keep, "")? {
            self.remove(&name)?;
        }
        Ok(())
    }

    /// The artifacts that storing `name` will make [`Self::keep_newest`] delete: those of its
    /// kind past the newest `keep - 1`, since the upload becomes the newest. The budget does
    /// not count them. On 2026-12-03 a third `cloud-target` pack was refused as over the
    /// budget, although `artifact_keep = { cloud-target = 2 }` would have deleted the oldest
    /// once it was stored, so the newest pack on the hub fell behind the green commit. They
    /// are deleted only after the upload is stored, so a failed upload loses nothing, and the
    /// directory may pass the budget by them while it runs.
    fn replaced_by(&self, name: &str) -> io::Result<Vec<String>> {
        let Some(kind) = artifact_kind(name) else {
            return Ok(Vec::new());
        };
        let keep = self.keep.get(kind).map_or(0, |keep| *keep as usize);
        self.past_keep(kind, keep.saturating_sub(1), name)
    }

    /// The artifacts of the hub whose database is `database`: `artifacts/` in the same directory.
    pub fn beside(database: &Path, budget: u64) -> ArtifactFiles {
        ArtifactFiles::new(database.with_file_name("artifacts"), budget)
    }

    /// `[hub] artifact_keep`: how many artifacts of each kind the store keeps.
    pub fn keep(&self) -> &BTreeMap<String, u32> {
        &self.keep
    }

    /// The most the stored artifacts may total, in bytes.
    pub fn budget(&self) -> u64 {
        self.budget
    }

    /// Bytes available on the artifact volume. Before the first upload, use the directory
    /// that will contain the store without creating the store for a read request.
    pub fn available_bytes(&self) -> io::Result<u64> {
        for dir in self.dir.ancestors() {
            let dir = if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            };
            if dir.try_exists()? {
                return (self.measure_space)(dir);
            }
        }
        Err(io::Error::from(io::ErrorKind::NotFound))
    }

    /// Streams `body` into the artifact `name`, which the caller has checked with
    /// [`artifact_kind`], replacing one of the same name. `length` is the request's
    /// `Content-Length`, when it sent one. Returns the bytes stored.
    pub fn write(
        &self,
        name: &str,
        body: &mut dyn Read,
        length: Option<u64>,
    ) -> Result<u64, Refused> {
        // The budget also counts the bytes of uploads already in flight.
        let replaced = self.replaced_by(name)?;
        let others: u64 = self
            .entries()?
            .iter()
            .filter(|artifact| artifact.name != name && !replaced.contains(&artifact.name))
            .map(|artifact| artifact.bytes)
            .sum();
        let budget_room = self.budget.saturating_sub(others);
        let budget_full = || {
            Refused::Full(format!(
                "artifact storage is full: the other artifacts total {} and the budget \
                 (`[hub] artifact_budget_gb`) is {}",
                size_text(others),
                size_text(self.budget)
            ))
        };
        if length.is_some_and(|length| length > budget_room) {
            return Err(budget_full());
        }
        fs::create_dir_all(&self.dir)?;
        // Replaced packs stay on disk until the temporary file is complete.
        let available = self.available_bytes()?;
        if let Some(required) = length.filter(|&required| required > available) {
            return Err(Refused::Full(filesystem_full(required, available)));
        }
        let room = budget_room.min(available);
        let n = UPLOADS.fetch_add(1, Ordering::Relaxed);
        let temporary = self
            .dir
            .join(format!("{TEMPORARY}{}-{n}", std::process::id()));
        let stored = (|| {
            let mut file = fs::File::create(&temporary)?;
            let received = io::copy(&mut (&mut *body).take(room), &mut file)?;
            if received == room && io::copy(&mut body.take(1), &mut io::sink())? != 0 {
                return Err(if available < budget_room {
                    Refused::Full(filesystem_full(room.saturating_add(1), available))
                } else {
                    budget_full()
                });
            }
            if let Some(expected) = length.filter(|expected| *expected != received) {
                return Err(Refused::Short { expected, received });
            }
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, self.dir.join(name))?;
            Ok(received)
        })();
        if stored.is_err() {
            let _ = fs::remove_file(&temporary);
            return stored;
        }
        // A replaced artifact is a new file, so it is mirrored again.
        let _ = fs::remove_file(self.dir.join(mirror::marker(name)));
        if let Some(kind) = artifact_kind(name)
            && let Err(error) = self.keep_newest(kind)
        {
            eprintln!("ignite hub: pruning old artifacts after storing {name} failed: {error}");
        }
        self.mirror_pending();
        stored
    }

    /// The artifact `name` opened for reading, with its length; `NotFound` for a name that is
    /// not an artifact's.
    pub fn open(&self, name: &str) -> io::Result<(fs::File, u64)> {
        if artifact_kind(name).is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "not an artifact name",
            ));
        }
        let file = fs::File::open(self.dir.join(name))?;
        let bytes = file.metadata()?.len();
        Ok((file, bytes))
    }

    /// Every stored artifact, by name; none when the directory does not exist yet. Temporary
    /// files and any file whose name is not an artifact's are left out.
    pub fn list(&self) -> io::Result<Vec<Artifact>> {
        Ok(self
            .entries()?
            .into_iter()
            .filter(|artifact| artifact_kind(&artifact.name).is_some())
            .collect())
    }

    /// Every file in the directory, by name.
    fn entries(&self) -> io::Result<Vec<Artifact>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut files = Vec::new();
        for entry in entries {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if !metadata.is_file() {
                continue;
            }
            let millis = metadata
                .modified()?
                .duration_since(UNIX_EPOCH)
                .map_or(0, |age| i64::try_from(age.as_millis()).unwrap_or(i64::MAX));
            files.push(Artifact {
                name: entry.file_name().to_string_lossy().into_owned(),
                bytes: metadata.len(),
                modified: Timestamp::from_millis(millis),
            });
        }
        files.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(files)
    }

    /// Deletes every artifact uploaded more than `max_age_seconds` before `now`, except the newest
    /// of each kind, which is the one a download asks for. Upkeep calls it while the hub's volume
    /// is short of space (`crate::upkeep::reclaim`). Returns the names deleted.
    pub fn shed(&self, now: Timestamp, max_age_seconds: f64) -> io::Result<Vec<String>> {
        let mut newest: BTreeMap<String, Artifact> = BTreeMap::new();
        let mut old = Vec::new();
        for artifact in self.list()? {
            let kind = artifact_kind(&artifact.name).unwrap_or_default().to_owned();
            let replaces = newest.get(&kind).is_none_or(|kept| {
                (artifact.modified, &artifact.name) > (kept.modified, &kept.name)
            });
            let candidate = if replaces {
                newest.insert(kind, artifact)
            } else {
                Some(artifact)
            };
            old.extend(candidate);
        }
        let mut deleted = Vec::new();
        for artifact in old {
            if now.seconds_since(artifact.modified) > max_age_seconds {
                self.remove(&artifact.name)?;
                deleted.push(artifact.name);
            }
        }
        deleted.sort();
        Ok(deleted)
    }

    /// One pass of upkeep at `now`: deletes each artifact older than the newest
    /// `[hub] artifact_keep` (or [`KEEP_PER_KIND`] when unset) of its kind, then the oldest of
    /// the rest until they fit the budget, and each temporary file older than an hour. Returns
    /// the names deleted.
    pub fn tidy(&self, now: Timestamp) -> io::Result<Vec<String>> {
        let mut deleted = Vec::new();
        let mut kinds: BTreeMap<String, Vec<Artifact>> = BTreeMap::new();
        for file in self.entries()? {
            if file.name.starts_with(TEMPORARY) {
                if now.seconds_since(file.modified) >= ABANDONED_SECONDS {
                    deleted.push(file.name);
                }
            } else if let Some(kind) = artifact_kind(&file.name) {
                kinds.entry(kind.to_owned()).or_default().push(file);
            }
        }
        // Kept artifacts that are not the newest of their kind, which the budget may take.
        let mut spare = Vec::new();
        let mut total = 0u64;
        for (kind, mut artifacts) in kinds {
            let keep = self
                .keep
                .get(&kind)
                .map_or(KEEP_PER_KIND, |keep| *keep as usize);
            // Newest first; two uploaded in the same millisecond are ordered by name.
            artifacts.sort_by(|a, b| (b.modified, &b.name).cmp(&(a.modified, &a.name)));
            for (rank, artifact) in artifacts.into_iter().enumerate() {
                if rank >= keep {
                    deleted.push(artifact.name);
                    continue;
                }
                total += artifact.bytes;
                if rank > 0 {
                    spare.push(artifact);
                }
            }
        }
        // Over the budget, as after it was lowered: the oldest go first, but never the newest
        // artifact of a kind, which is the one a download asks for.
        spare.sort_by(|a, b| (a.modified, &a.name).cmp(&(b.modified, &b.name)));
        for artifact in spare {
            if total <= self.budget {
                break;
            }
            total -= artifact.bytes;
            deleted.push(artifact.name);
        }
        for name in &deleted {
            self.remove(name)?;
        }
        // A marker whose artifact is gone.
        for file in self.entries()? {
            if let Some(name) = file.name.strip_prefix(mirror::MARKER)
                && !self.dir.join(name).exists()
            {
                let _ = fs::remove_file(self.dir.join(&file.name));
            }
        }
        Ok(deleted)
    }
}
