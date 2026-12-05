//! Optional files are installed beside a version's base files after the base is ready.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use super::{FIRST_RETRY, MAX_RETRY, POLL_INTERVAL, Poller};
use crate::download::{self, Try};
use crate::manifest::{File, Manifest};
use crate::paths::{MANIFEST, is_name};
use crate::{Current, link_or_copy};

/// Optional assets the app wants at startup, and how to wake it once they are ready.
pub struct GroupOptions {
    /// The running version's signed manifest is here. For the seed, this may be outside the
    /// update folder. Files downloaded for either kind of install go in the update folder.
    pub running_dir: Option<PathBuf>,
    /// The names of the groups the current setting asks for.
    pub wanted: Vec<String>,
    /// Wakes the app's main thread, which takes the ready groups from the updater.
    pub wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// One verified file of a [`ReadyGroup`].
pub struct ReadyFile {
    /// The file's path on disk.
    pub path: PathBuf,
    /// The file's contents, verified against the signed manifest's size and SHA-256.
    pub bytes: Vec<u8>,
}

/// A wanted group whose files for the running version have all been verified.
pub struct ReadyGroup {
    /// The name of the group in the manifest.
    pub name: String,
    /// The verified files the app can register directly.
    pub files: Vec<ReadyFile>,
}

pub(super) struct Groups {
    options: GroupOptions,
    /// The groups already verified for each manifest used this run.
    complete: HashSet<(String, u64, String)>,
    retry: Duration,
}

impl Groups {
    pub(super) fn new(options: GroupOptions) -> Self {
        Self {
            options,
            complete: HashSet::new(),
            retry: FIRST_RETRY,
        }
    }

    fn wants(&self, group: &str) -> bool {
        group != "base" && self.options.wanted.iter().any(|wanted| wanted == group)
    }

    pub(super) fn set_wanted(&mut self, poller: &Poller, wanted: Vec<String>) {
        self.complete.retain(|(_, _, group)| wanted.contains(group));
        self.options.wanted = wanted;
        self.retry = FIRST_RETRY;
        poller
            .shared
            .groups_ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|group| self.wants(&group.name));
    }

    fn read(&self, poller: &Poller, sha: &str) -> Option<Manifest> {
        let installed = poller.config.layout.version(sha);
        let dir = self.source(poller, sha).unwrap_or(&installed);
        let bytes = fs::read(dir.join(MANIFEST)).ok()?;
        let signature = fs::read(dir.join("manifest.sig")).ok()?;
        let manifest = poller.verified_manifest(&bytes, &signature).ok()?;
        (manifest.sha == sha).then_some(manifest)
    }

    fn source(&self, poller: &Poller, sha: &str) -> Option<&Path> {
        (sha == poller.config.sha)
            .then_some(self.options.running_dir.as_deref())
            .flatten()
    }

    /// Tries every wanted group independently. A missing file on the server cannot hold up
    /// another group's delivery or the next base poll. Partial downloads are kept for retry.
    pub(super) fn fetch(&mut self, poller: &Poller) -> Duration {
        let ready = poller.shared.ready();
        let current = Current::read(&poller.config.layout.current_file())
            .ok()
            .flatten();
        let kept: HashSet<_> = std::iter::once(poller.config.sha.as_str())
            .chain(ready.as_deref())
            .chain(current.iter().map(|current| current.current.as_str()))
            .chain(
                current
                    .as_ref()
                    .and_then(|current| current.previous.as_deref()),
            )
            .chain(
                current
                    .as_ref()
                    .and_then(|current| current.pending.as_deref()),
            )
            .filter(|sha| is_name(sha))
            .collect();
        let manifests: Vec<_> = kept
            .iter()
            .filter_map(|sha| self.read(poller, sha))
            .collect();
        self.prune(poller, &manifests, manifests.len() == kept.len());
        let mut retry = false;
        for sha in std::iter::once(poller.config.sha.as_str()).chain(ready.as_deref()) {
            let Some(manifest) = manifests.iter().find(|manifest| manifest.sha == sha) else {
                continue;
            };
            for name in &self.options.wanted {
                if !self.wants(name) {
                    continue;
                }
                let key = (sha.to_owned(), manifest.serial, name.to_owned());
                if self.complete.contains(&key) {
                    continue;
                }
                let for_running = sha == poller.config.sha;
                match self.fetch_group(poller, manifest, name, for_running) {
                    Ok(Some(files)) => {
                        if poller.shared.interrupted(true) {
                            return Duration::ZERO;
                        }
                        if for_running {
                            self.publish(
                                poller,
                                ReadyGroup {
                                    name: name.clone(),
                                    files,
                                },
                            );
                        }
                        self.complete.insert(key);
                    }
                    Ok(None) => {
                        if poller.shared.interrupted(true) {
                            return Duration::ZERO;
                        }
                    }
                    Err(error) => {
                        eprintln!("updater: optional group {name} for {sha}: {error}");
                        retry = true;
                    }
                }
            }
        }
        if retry {
            let wait = self.retry;
            self.retry = (self.retry * 2).min(MAX_RETRY);
            wait
        } else {
            self.retry = FIRST_RETRY;
            POLL_INTERVAL
        }
    }

    fn fetch_group(
        &self,
        poller: &Poller,
        manifest: &Manifest,
        name: &str,
        load_bytes: bool,
    ) -> Result<Option<Vec<ReadyFile>>, String> {
        let folder = poller.config.layout.version(&manifest.sha);
        let mut files = Vec::new();
        for file in manifest.files.iter().filter(|file| file.group == name) {
            if poller.shared.interrupted(true) {
                return Ok(None);
            }
            let installed = folder.join(&file.path);
            let source = self
                .source(poller, &manifest.sha)
                .map(|source| source.join(&file.path));
            if let Some(source) = source
                && source != installed
                && let Some(bytes) = check_file(&source, file, load_bytes)
            {
                files.push(ReadyFile {
                    path: source,
                    bytes,
                });
                continue;
            }
            let bytes = if let Some(bytes) = check_file(&installed, file, load_bytes) {
                bytes
            } else {
                remove(&installed).map_err(|error| error.to_string())?;
                let stored = poller.config.layout.stored(&file.sha256);
                if !verified(&stored, file) {
                    remove(&stored).map_err(|error| error.to_string())?;
                    match download::try_once(poller, file, true)? {
                        Try::Done => {}
                        Try::Mismatch(error) => return Err(error),
                        Try::Stopped => return Ok(None),
                    }
                }
                link_or_copy(&stored, &installed).map_err(|error| error.to_string())?;
                check_file(&installed, file, load_bytes).ok_or_else(|| {
                    format!("{} did not match its signed hash after install", file.path)
                })?
            };
            files.push(ReadyFile {
                path: installed,
                bytes,
            });
        }
        Ok((!files.is_empty()).then_some(files))
    }

    fn publish(&self, poller: &Poller, group: ReadyGroup) {
        poller
            .shared
            .groups_ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(group);
        if let Some(wake) = &self.options.wake {
            wake();
        }
    }

    fn prune(&self, poller: &Poller, manifests: &[Manifest], all_known: bool) {
        let mut needed = HashSet::new();
        let mut unused = HashSet::new();
        let layout = &poller.config.layout;
        for manifest in manifests {
            let folder = layout.version(&manifest.sha);
            for file in &manifest.files {
                if file.group == "base" || self.wants(&file.group) {
                    needed.insert(file.sha256.as_str());
                } else {
                    if let Err(error) = remove(&folder.join(&file.path)) {
                        eprintln!("updater: could not remove {}: {error}", file.path);
                    }
                    unused.insert(file.sha256.as_str());
                }
            }
        }
        if all_known {
            for hash in unused.difference(&needed) {
                if let Err(error) = remove(&layout.stored(hash)) {
                    eprintln!("updater: could not remove stored file {hash}: {error}");
                }
            }
        }
    }
}

fn check_file(path: &Path, file: &File, load_bytes: bool) -> Option<Vec<u8>> {
    if load_bytes {
        read_verified(path, file)
    } else {
        verified(path, file).then(Vec::new)
    }
}

fn read_verified(path: &Path, file: &File) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() != file.size {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    (bytes.len() as u64 == file.size && download::hash_bytes(&bytes) == file.sha256)
        .then_some(bytes)
}

fn verified(path: &Path, file: &File) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == file.size)
        && download::hash(path).is_ok_and(|hash| hash == file.sha256)
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
