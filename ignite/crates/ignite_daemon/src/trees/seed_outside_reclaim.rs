//! Reclaiming an idle tool cache outside a cloud checkout.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use ignite_core::config::OutsideCache;
use ignite_core::ids::TreeId;

use super::super::disk::{directories, remove_output, size};
use super::super::{Trees, command_lock};
use super::outside::{DeferredEntry, defer_again};
use super::{home, recorded};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OutsideReclaim {
    pub(crate) home: PathBuf,
    pub(crate) caches: BTreeMap<String, OutsideCache>,
}

impl OutsideReclaim {
    pub(crate) fn new(caches: &BTreeMap<String, OutsideCache>) -> Option<Self> {
        if caches.is_empty() {
            return None;
        }
        Some(Self {
            home: home().ok()?,
            caches: caches.clone(),
        })
    }
}

#[derive(Default)]
pub(crate) struct OutsideCleanup {
    pub(crate) reclaimed: u64,
    pub(crate) blocked: Option<&'static str>,
}

impl Trees {
    /// A family keeps the cache from the start of restoration through its last check attempt.
    /// This is separate from the tree command lock because other families use neither the
    /// outside output nor the tool that owns it.
    pub(crate) fn hold_outside_cache(
        &self,
        tree: &TreeId,
        family: &str,
    ) -> io::Result<Option<File>> {
        if !self
            .config()
            .outside_reclaim
            .get()
            .as_ref()
            .as_ref()
            .is_some_and(|config| config.caches.values().any(|cache| cache.family == family))
        {
            return Ok(None);
        }
        let checkout = self
            .path(tree)
            .ok_or_else(|| io::Error::other(format!("no checkout for {tree}")))?;
        let lock = outside_lock(&checkout)?;
        lock.lock_shared()?;
        Ok(Some(lock))
    }

    /// The tool's lock also protects manual runs, which do not take the check family's lock.
    pub(super) fn lock_outside_tools(&self, family: &str) -> io::Result<Option<Vec<File>>> {
        let config = self.config().outside_reclaim.get();
        let mut locks = Vec::new();
        if let Some(config) = config.as_ref() {
            for cache in config
                .caches
                .values()
                .filter(|cache| cache.family == family)
            {
                let Some(lock) = try_tool_lock(&config.home, cache)? else {
                    return Ok(None);
                };
                locks.push(lock);
            }
        }
        Ok(Some(locks))
    }

    pub(crate) fn reclaim_outside_cache(
        &self,
        tree: &TreeId,
        may_discard: &impl Fn() -> bool,
    ) -> io::Result<OutsideCleanup> {
        let config = self.config().outside_reclaim.get();
        let mut cleanup = OutsideCleanup::default();
        let (Some(config), Some(checkout)) = (config.as_ref(), self.path(tree)) else {
            return Ok(cleanup);
        };
        if !may_discard() {
            return Ok(cleanup);
        }
        let lease = outside_lock(&checkout)?;
        if !try_lock(&lease, File::try_lock)? {
            cleanup.blocked = Some("checks using a cloud build pack's outside output");
            return Ok(cleanup);
        }
        // A seed or repack moves files into the same cache and takes the tree lock exclusively.
        // Other families can keep reading their own outputs while this cache is discarded.
        let command = command_lock(&checkout)?;
        if !try_lock(&command, File::try_lock_shared)? {
            cleanup.blocked = Some("a cloud build pack unpack or tree cleanup");
            return Ok(cleanup);
        }
        let Some(commit) = recorded(&checkout) else {
            return Ok(cleanup);
        };
        for (dir, cache) in &config.caches {
            if !may_discard() {
                break;
            }
            let Some(output) = cache_path(&config.home, &cache.home).filter(|output| {
                fs::symlink_metadata(output).is_ok_and(|meta| meta.is_dir())
                    && same_volume(output, &checkout)
            }) else {
                continue;
            };
            let Some(_tool) = try_tool_lock(&config.home, cache)? else {
                cleanup.blocked = Some("the tool using a cloud build pack's outside output");
                continue;
            };
            let bytes = size(std::slice::from_ref(&output))?;
            defer_again(
                &checkout,
                &commit,
                DeferredEntry {
                    dir: dir.clone(),
                    families: vec![cache.family.clone()],
                },
            )?;
            remove_output(&output)?;
            cleanup.reclaimed = cleanup.reclaimed.saturating_add(bytes);
            self.report_cleanup(format!(
                "discarded an idle {} cache in {tree} to make room for the build ({bytes} bytes)",
                cache.family
            ));
            self.record_tree_event(
                &self.lock(),
                tree,
                "clean",
                Some(format!("idle {} cache", cache.family)),
                Some(bytes),
                None,
            );
        }
        Ok(cleanup)
    }
}

fn try_tool_lock(home: &Path, cache: &OutsideCache) -> io::Result<Option<File>> {
    let Some(path) = cache_path(home, &cache.lock)
        .filter(|lock| !fs::symlink_metadata(lock).is_ok_and(|meta| meta.is_symlink()))
    else {
        return Ok(None);
    };
    let file = open_lock(&path)?;
    Ok(try_lock(&file, File::try_lock)?.then_some(file))
}

fn cache_path(home: &Path, relative: &str) -> Option<PathBuf> {
    directories(home, &BTreeSet::from([relative.to_owned()])).pop()
}

fn outside_lock(checkout: &Path) -> io::Result<File> {
    open_lock(&checkout.with_file_name(format!(
        ".{}.outside-cache.lock",
        checkout.file_name().unwrap_or_default().to_string_lossy()
    )))
}

fn open_lock(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn try_lock(file: &File, lock: impl FnOnce(&File) -> Result<(), TryLockError>) -> io::Result<bool> {
    match lock(file) {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(unix)]
fn same_volume(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(a)
        .and_then(|a| fs::metadata(b).map(|b| a.dev() == b.dev()))
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn same_volume(_: &Path, _: &Path) -> bool {
    false
}
