//! The spool: a folder, `<data>/telemetry/spool/`, holding one file per item waiting to be sent.
//!
//! An item's file is named `<kind>-<unix ms>-<random>.item`. Its first line is a JSON object of
//! string headers (what the item's sender needs besides the body, such as a replay's game id),
//! and the rest of the file is the body. Every write goes to a temporary file in the same folder,
//! is synced to disk and is then renamed into place, so the uploader never reads half an item.
//!
//! The spool is capped at a number of bytes and a number of files. Past either cap the oldest
//! items of the least important kinds are dropped first: analytics and replays, then crash
//! reports, and bug reports last.

use std::collections::BTreeMap;
use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;

use crate::constants::{SPOOL_MAX_BYTES, SPOOL_MAX_FILES};
use crate::journal::{self, Journal, Level};

/// What an item is, which says where it is sent and what consent governs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A batch of `PostHog` events, as a JSON array. Governed by "Collect gameplay logs".
    Analytics,
    /// A Sentry envelope. Governed by "Collect crash reports".
    Envelope,
    /// A crash's minidump. Governed by "Collect crash reports".
    Minidump,
    /// A gzipped replay of one game. Governed by "Collect gameplay logs".
    Replay,
    /// A zipped bug report the player chose to send. No switch governs it.
    Bundle,
}

impl Kind {
    /// Every kind, in the order of [`Kind::index`].
    pub const ALL: [Self; 5] = [
        Self::Analytics,
        Self::Envelope,
        Self::Minidump,
        Self::Replay,
        Self::Bundle,
    ];

    /// The kind's position in [`Kind::ALL`], for tables indexed by kind.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The name an item's file starts with.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Analytics => "analytics",
            Self::Envelope => "envelope",
            Self::Minidump => "minidump",
            Self::Replay => "replay",
            Self::Bundle => "bundle",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Which items are sent first: crash reports before everything else.
    #[must_use]
    pub const fn send_rank(self) -> u8 {
        match self {
            Self::Envelope | Self::Minidump => 0,
            Self::Analytics | Self::Replay | Self::Bundle => 1,
        }
    }

    /// Which items are dropped first when the spool is over its cap: lowest first.
    #[must_use]
    pub const fn keep_rank(self) -> u8 {
        match self {
            Self::Analytics | Self::Replay => 0,
            Self::Envelope | Self::Minidump => 1,
            Self::Bundle => 2,
        }
    }
}

/// The headers an item carries beside its body.
pub type Headers = BTreeMap<String, String>;

/// One item's file in the spool, as listed, without its contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    /// When it was written, from its name.
    pub unix_ms: u64,
    pub path: PathBuf,
    pub bytes: u64,
}

/// One item, read whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub unix_ms: u64,
    pub path: PathBuf,
    pub headers: Headers,
    pub body: Vec<u8>,
}

/// The spool's caps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub bytes: u64,
    pub files: usize,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            bytes: SPOOL_MAX_BYTES,
            files: SPOOL_MAX_FILES,
        }
    }
}

/// The spool folder.
#[derive(Clone)]
pub struct Spool {
    dir: PathBuf,
    caps: Caps,
    journal: Journal,
}

impl Spool {
    /// The spool under the data folder `data`. Its folder is made on the first write.
    #[must_use]
    pub fn new(data: &Path, caps: Caps) -> Self {
        Self {
            dir: data.join("telemetry").join("spool"),
            caps,
            journal: journal::stderr(),
        }
    }

    /// The same spool, journaling its drops to `journal`.
    #[must_use]
    pub fn with_journal(mut self, journal: Journal) -> Self {
        self.journal = journal;
        self
    }

    /// The spool's folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Writes an item, written at `unix_ms`, then drops items until the spool is within its
    /// caps.
    pub fn write(
        &self,
        kind: Kind,
        unix_ms: u64,
        headers: &Headers,
        body: &[u8],
    ) -> io::Result<PathBuf> {
        let mut bytes = serde_json::to_vec(headers).map_err(io::Error::other)?;
        bytes.push(b'\n');
        bytes.extend_from_slice(body);
        let file = self
            .dir
            .join(format!("{}-{unix_ms}-{:016x}.item", kind.name(), random()));
        write_atomically(&file, &bytes)?;
        self.enforce_caps();
        Ok(file)
    }

    /// Every item, in the order they are sent: crash reports first, then oldest first.
    #[must_use]
    pub fn entries(&self) -> Vec<Entry> {
        let Ok(read) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut entries: Vec<Entry> = read
            .filter_map(Result::ok)
            .filter_map(|e| {
                let path = e.path();
                let (kind, unix_ms) = parse_name(path.file_name()?.to_str()?)?;
                let bytes = e.metadata().ok()?.len();
                Some(Entry {
                    kind,
                    unix_ms,
                    path,
                    bytes,
                })
            })
            .collect();
        entries.sort_by(|a, b| {
            (a.kind.send_rank(), a.unix_ms, &a.path).cmp(&(b.kind.send_rank(), b.unix_ms, &b.path))
        });
        entries
    }

    /// Reads an item whole. `None` when it is gone or is not an item, which is journaled and
    /// deleted.
    #[must_use]
    pub fn read(&self, entry: &Entry) -> Option<Item> {
        let bytes = fs::read(&entry.path).ok()?;
        let split = bytes.iter().position(|&b| b == b'\n');
        let headers = split.and_then(|n| serde_json::from_slice::<Headers>(&bytes[..n]).ok());
        let (Some(n), Some(headers)) = (split, headers) else {
            (self.journal)(
                Level::Warn,
                "dropped an unreadable spool item",
                json!({ "kind": entry.kind.name() }),
            );
            self.remove(&entry.path);
            return None;
        };
        Some(Item {
            kind: entry.kind,
            unix_ms: entry.unix_ms,
            path: entry.path.clone(),
            headers,
            body: bytes[n + 1..].to_vec(),
        })
    }

    /// Deletes an item's file.
    pub fn remove(&self, path: &Path) {
        // Gone already is as good as deleted.
        let _ = fs::remove_file(path);
    }

    /// Deletes every item for which `forbidden` holds, and says how many it deleted.
    pub fn remove_where(&self, forbidden: impl Fn(Kind) -> bool) -> usize {
        let doomed: Vec<Entry> = self
            .entries()
            .into_iter()
            .filter(|e| forbidden(e.kind))
            .collect();
        for entry in &doomed {
            self.remove(&entry.path);
        }
        doomed.len()
    }

    /// Drops the least important items until the spool is within both caps.
    fn enforce_caps(&self) {
        let mut entries = self.entries();
        let mut bytes: u64 = entries.iter().map(|e| e.bytes).sum();
        if bytes <= self.caps.bytes && entries.len() <= self.caps.files {
            return;
        }
        entries.sort_by(|a, b| {
            (a.kind.keep_rank(), a.unix_ms, &a.path).cmp(&(b.kind.keep_rank(), b.unix_ms, &b.path))
        });
        let mut files = entries.len();
        for entry in entries {
            if bytes <= self.caps.bytes && files <= self.caps.files {
                break;
            }
            self.remove(&entry.path);
            bytes -= entry.bytes;
            files -= 1;
            (self.journal)(
                Level::Warn,
                "the spool was full, so an item was dropped",
                json!({ "kind": entry.kind.name(), "bytes": entry.bytes }),
            );
        }
    }
}

/// The kind and time in an item's file name, `<kind>-<unix ms>-<random>.item`.
fn parse_name(name: &str) -> Option<(Kind, u64)> {
    let stem = name.strip_suffix(".item")?;
    let mut parts = stem.split('-');
    let kind = Kind::from_name(parts.next()?)?;
    let unix_ms = parts.next()?.parse().ok()?;
    parts.next()?;
    Some((kind, unix_ms))
}

/// A number no other item written by any process is likely to share.
fn random() -> u64 {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    RandomState::new().hash_one((std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)))
}

/// Writes `bytes` to a temporary file beside `file`, syncs it and renames it over `file`, so a
/// reader sees the old contents or the new, never part of them.
pub fn write_atomically(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = file.parent().ok_or_else(|| io::Error::other("no folder"))?;
    fs::create_dir_all(dir)?;
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let partial = dir.join(format!(".{name}.{:016x}.tmp", random()));
    let written = (|| {
        let mut out = fs::File::create(&partial)?;
        out.write_all(bytes)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&partial, file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_parsed_back() {
        assert_eq!(
            parse_name("replay-1700000000000-00ff00ff00ff00ff.item"),
            Some((Kind::Replay, 1_700_000_000_000))
        );
        assert_eq!(parse_name(".replay-1-2.item.ab.tmp"), None);
        assert_eq!(parse_name("other-1-2.item"), None);
    }
}
