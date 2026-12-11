//! The recordings pack: every recording in one file, built once for each state of the sources
//! a recording depends on and shared by every worktree on the machine (docs/vellum-3d.md,
//! "Recordings").
//!
//! The file is `recordings-<hash>.bin` in the cache directory, where the hash is
//! [`sources::hash`] of [`sources::sources`]. Of several processes that find it missing, one
//! builds it while holding `recordings-<hash>.lock`, writes it under a name of its own and
//! renames it into place; the others wait on the lock and read the finished file. A pack that
//! was built or read in the last [`KEPT_FOR`] is kept, as are the newest [`KEPT`], up to
//! [`MOST`]; older ones are deleted.
//!
//! A build copies from an earlier pack each recording that read no card file which changed
//! since, when the two packs' other sources are the same, and records only the rest
//! ([`ensure_reusing`], `reuse`).
//!
//! The file is postcard: the format version, then each recording's name, seat, number of views
//! and either its messages as deflated JSON text or why it could not be recorded. A message
//! holds JSON values, which postcard cannot read back, so each recording's messages stay JSON,
//! deflated one recording at a time (a pack's views repeat, so about 30 times smaller), and are
//! parsed only when that recording is asked for.

mod reuse;
pub mod sources;

pub use reuse::Reads;

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use vellum_protocol::Seat;
use vellum_protocol::ipc::{FixtureMessage, GAME_UPDATE};

/// How many packs the cache keeps however old they are: the newest, by when they were last
/// built or read.
pub const KEPT: usize = 3;

/// How long after its last build or read a pack is kept. When the cache kept only the newest
/// [`KEPT`], the worktrees of the machine, each at its own state of the sources, built three
/// packs within three minutes on 2026-11-16, so a fast check's pack was deleted while its
/// tests still ran and they failed with "the recordings pack for the present sources is
/// missing".
pub const KEPT_FOR: Duration = Duration::from_hours(6);

/// The most packs kept, whatever their age: a pack is about 15 MB.
pub const MOST: usize = 48;

/// A pack read again sooner than this after its last mark is not marked again (`mark_used`).
const MARK_EVERY: Duration = Duration::from_secs(60);

/// The pack format's version, which a reader requires. The hash covers it too, so a pack of an
/// older format is built again, not misread.
pub const VERSION: u32 = 2;

/// How hard each recording is deflated: of the levels measured, 6 made the pack 8 MB from
/// 261 MB of JSON and 1 made it 16 MB, at a cost of about a second of CPU time over the pack.
const DEFLATE_LEVEL: u8 = 6;

/// One recording, as a recorder made it: its name (a fixture's, or a card spec moment's as
/// `<card>/<moment>`), the seat it is seen from, and its messages or why it could not be made.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    pub name: String,
    pub seat: Seat,
    pub messages: Result<Vec<FixtureMessage>, String>,
}

/// What makes recordings: `vellum_cli`'s fixture and spec recorders, or a test's stand-in.
pub trait Recorder: Sync {
    /// Sends each finished recording to `write`, which may be called from several threads.
    ///
    /// # Errors
    ///
    /// Stops recording when `write` fails and returns its error.
    fn record(&self, write: &(dyn Fn(Recorded) -> io::Result<()> + Sync)) -> io::Result<()>;

    /// As [`Recorder::record`], but without the recordings that `copies` supplies from an
    /// earlier pack. A recorder asks `copies` only about recordings it would make. This one
    /// makes them all and drops those.
    ///
    /// # Errors
    ///
    /// As [`Recorder::record`].
    fn record_except(
        &self,
        copies: &dyn Copies,
        write: &(dyn Fn(Recorded) -> io::Result<()> + Sync),
    ) -> io::Result<()> {
        self.record(&|recorded| {
            if copies.copy(&recorded.name) {
                Ok(())
            } else {
                write(recorded)
            }
        })
    }

    /// The modules of the cards `recorded` read, as its card files are named
    /// ([`sources::card_module`]), or `None` when the recorder cannot tell, so that it is
    /// never copied into a later pack. `json` is its messages as JSON text, when it has them.
    fn reads(&self, _recorded: &Recorded, _json: Option<&[u8]>) -> Option<BTreeSet<String>> {
        None
    }
}

/// The recordings an earlier pack can supply to a build, which then copies them (`reuse`).
pub trait Copies: Sync {
    /// Whether the recordings called `name` can be copied. When they can, they will be.
    fn copy(&self, name: &str) -> bool;

    /// Whether the earlier pack has recordings whose names start with `prefix` and all of them
    /// can be copied. When they can, they will be. A recorder that finds which recordings it
    /// makes by playing (a card's spec moments) skips finding those under a prefix copied
    /// whole, so that a card edit plays again only the cards whose recordings read it.
    fn copy_all(&self, prefix: &str) -> bool;
}

/// Copies nothing: a build that records everything.
pub struct NoCopies;

impl Copies for NoCopies {
    fn copy(&self, _name: &str) -> bool {
        false
    }

    fn copy_all(&self, _prefix: &str) -> bool {
        false
    }
}

/// The [`Copies`] of `previous`, remembering what it promised to copy.
struct Copier<'a> {
    previous: Option<&'a reuse::Previous>,
    copied: Mutex<BTreeSet<String>>,
}

impl Copies for Copier<'_> {
    fn copy(&self, name: &str) -> bool {
        let reusable = self.previous.is_some_and(|p| p.reusable(name));
        if reusable {
            lock(&self.copied).insert(name.to_owned());
        }
        reusable
    }

    fn copy_all(&self, prefix: &str) -> bool {
        let Some(previous) = self.previous else {
            return false;
        };
        let names = previous.names(prefix);
        let reusable = !names.is_empty() && names.iter().all(|name| previous.reusable(name));
        if reusable {
            lock(&self.copied).extend(names.into_iter().map(str::to_owned));
        }
        reusable
    }
}

/// One recording as the pack holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry<'a> {
    pub name: &'a str,
    /// The seat's index: 0 or 1.
    pub seat: u8,
    /// How many `game-update` events its messages hold.
    pub views: u32,
    /// Its messages as a JSON array, deflated, or why it could not be recorded. Postcard
    /// writes a slice of bytes as its length and then the bytes, and reads it back borrowed.
    #[serde(borrow)]
    pub messages: Result<&'a [u8], &'a str>,
}

impl Entry<'_> {
    #[must_use]
    pub fn seat(&self) -> Seat {
        Seat::try_new(self.seat).unwrap_or(Seat::P1)
    }
}

#[derive(Deserialize)]
struct Contents<'a> {
    version: u32,
    #[serde(borrow)]
    entries: Vec<Entry<'a>>,
}

/// The path of the pack built from sources whose hash is `hash`, in `dir`.
#[must_use]
pub fn path(dir: &Path, hash: &str) -> PathBuf {
    dir.join(format!("recordings-{hash}.bin"))
}

/// The client's part of the per-machine cache: `$VELLUM_CACHE/b3d`.
#[must_use]
pub fn cache_dir() -> PathBuf {
    machine_cache().join("b3d")
}

/// The per-machine cache: `$VELLUM_CACHE` when set, else `~/Library/Caches/vellum` on macOS,
/// `%LOCALAPPDATA%\vellum` on Windows and `$XDG_CACHE_HOME/vellum` (or `~/.cache/vellum`) on
/// Linux, the same rule as `default_cache` in `tools/src/vellum_tools/paths.py`.
#[must_use]
pub fn machine_cache() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|dir| !dir.is_empty());
    if let Some(dir) = var("VELLUM_CACHE") {
        return PathBuf::from(dir);
    }
    let home = || PathBuf::from(var("HOME").unwrap_or_default());
    let base = if cfg!(windows) {
        PathBuf::from(var("LOCALAPPDATA").unwrap_or_default())
    } else if cfg!(target_os = "macos") {
        home().join("Library/Caches")
    } else {
        var("XDG_CACHE_HOME").map_or_else(|| home().join(".cache"), PathBuf::from)
    };
    base.join("vellum")
}

/// The path of the pack for `hash` in `dir`, built first with `recorder` if it is missing. A
/// build prints one line saying so and how long it took, so that it is reported apart from the
/// time of whatever asked for it.
///
/// # Errors
///
/// When the directory, the lock or the file cannot be written.
pub fn ensure(dir: &Path, hash: &str, recorder: &dyn Recorder) -> Result<PathBuf, String> {
    ensure_reusing(dir, hash, None, recorder)
}

/// As [`ensure`], where `inputs` are the [`sources::Inputs`] the hash was made from. A build
/// then copies each recording of an earlier pack with the same `base` that read no card file
/// that changed since, and records only the rest (`reuse`).
///
/// # Errors
///
/// As [`ensure`].
pub fn ensure_reusing(
    dir: &Path,
    hash: &str,
    inputs: Option<&sources::Inputs>,
    recorder: &dyn Recorder,
) -> Result<PathBuf, String> {
    let pack = path(dir, hash);
    if pack.is_file() {
        mark_used(&pack);
        return Ok(pack);
    }
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let lock_path = dir.join(format!("recordings-{hash}.lock"));
    let lock = File::create(&lock_path).map_err(|e| format!("{}: {e}", lock_path.display()))?;
    // Released when `lock` is dropped, or by the system if this process dies holding it.
    lock.lock()
        .map_err(|e| format!("{}: {e}", lock_path.display()))?;
    if pack.is_file() {
        // Another process built it while this one waited.
        return Ok(pack);
    }
    let started = Instant::now();
    let temporary = dir.join(format!("recordings-{hash}.bin.{}.tmp", std::process::id()));
    let staging = dir.join(format!(
        "recordings-{hash}.entries.{}.tmp",
        std::process::id()
    ));
    let previous = inputs.and_then(|inputs| reuse::Previous::find(dir, inputs));
    let written = write_pack(&staging, &temporary, recorder, previous.as_ref()).and_then(
        |(bytes, reads, copied)| {
            if let Some(inputs) = inputs {
                let inputs = inputs.clone();
                reuse::write(&pack, &reuse::Sidecar { inputs, reads })?;
            }
            fs::rename(&temporary, &pack)?;
            Ok((bytes, copied))
        },
    );
    let _ = fs::remove_file(&staging);
    let (bytes, copied) = written.map_err(|e| {
        let _ = fs::remove_file(&temporary);
        format!("{}: {e}", pack.display())
    })?;
    let copied = previous.map_or_else(String::new, |previous| {
        format!(
            ", copying {copied} recordings from {}",
            previous.pack.display()
        )
    });
    eprintln!(
        "recordings: built {} ({} KB) in {:.1} s{copied}",
        pack.display(),
        bytes / 1024,
        started.elapsed().as_secs_f64()
    );
    prune(dir, &pack);
    drop(lock);
    Ok(pack)
}

/// Writes `recorded` as a pack at `path`, replacing any file there, for a pack made outside
/// the cache's build, such as the recording of a failed autoplayer run, which the `client`
/// tools open when `PACK_ENV` names it.
///
/// # Errors
///
/// When the folder or the file cannot be written.
pub fn write(path: &Path, recorded: Vec<Recorded>) -> Result<(), String> {
    /// Hands over recordings already made, once.
    struct Made(Mutex<Vec<Recorded>>);
    impl Recorder for Made {
        fn record(&self, write: &(dyn Fn(Recorded) -> io::Result<()> + Sync)) -> io::Result<()> {
            let made = std::mem::take(
                &mut *self
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
            made.into_iter().try_for_each(write)
        }
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let staging = path.with_extension("entries.tmp");
    let written = write_pack(&staging, path, &Made(Mutex::new(recorded)), None);
    let _ = fs::remove_file(&staging);
    written
        .map(drop)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Every recording in the pack at `path`, with its messages.
///
/// # Errors
///
/// When the file cannot be read or is not a pack of this version.
pub fn load(path: &Path) -> Result<Vec<Recorded>, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let entries = read(&bytes).map_err(|why| format!("{}: {why}", path.display()))?;
    Ok(entries
        .iter()
        .map(|entry| Recorded {
            name: entry.name.to_owned(),
            seat: entry.seat(),
            messages: messages(entry),
        })
        .collect())
}

/// Where one serialized entry was written, and where it belongs in the finished pack.
struct Staged {
    name: String,
    seat: u8,
    offset: u64,
    length: u64,
}

/// A full recording can hold thousands of JSON values. Encode it on the thread that
/// made it, append it to a temporary file, and keep only its index until all threads finish.
/// The recordings `previous` can supply are copied from it rather than made. Returns the
/// pack's size, what each recording read, and how many recordings were copied.
fn write_pack(
    staging: &Path,
    temporary: &Path,
    recorder: &dyn Recorder,
    previous: Option<&reuse::Previous>,
) -> io::Result<(u64, Reads, usize)> {
    let staging = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(staging)?;
    let staged = Mutex::new((staging, Vec::new()));
    let reads = Mutex::new(Reads::new());
    let copies = Copier {
        previous,
        copied: Mutex::new(BTreeSet::new()),
    };
    recorder.record_except(&copies, &|recorded| {
        let json = recorded
            .messages
            .as_ref()
            .ok()
            .map(|messages| serde_json::to_vec(messages).expect("messages serialize"));
        let read = recorder.reads(&recorded, json.as_deref());
        merge(&mut lock(&reads), &recorded.name, read);
        let entry = encode(&recorded, json.as_deref());
        let Recorded {
            name,
            seat,
            messages,
        } = recorded;
        drop(messages);
        let mut staged = staged
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (file, index) = &mut *staged;
        let offset = file.stream_position()?;
        file.write_all(&entry)?;
        index.push(Staged {
            name,
            seat: seat.get(),
            offset,
            length: entry.len() as u64,
        });
        Ok(())
    })?;
    let (mut staging, mut index) = staged
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut reads = reads
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let skipped = copies
        .copied
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut copy_count = 0;
    if let Some(previous) = previous {
        let entries = read(&previous.bytes).map_err(io::Error::other)?;
        for entry in entries.iter().filter(|entry| skipped.contains(entry.name)) {
            let bytes = postcard::to_stdvec(entry).expect("a pack entry serializes");
            let offset = staging.stream_position()?;
            staging.write_all(&bytes)?;
            index.push(Staged {
                name: entry.name.to_owned(),
                seat: entry.seat,
                offset,
                length: bytes.len() as u64,
            });
            merge(&mut reads, entry.name, previous.reads(entry.name));
            copy_count += 1;
        }
    }
    let mut output = BufWriter::new(File::create(temporary)?);
    // Postcard writes Contents as the version, the vector length, then each entry in order.
    let header = postcard::to_stdvec(&(VERSION, index.len())).expect("a pack header serializes");
    let bytes = header.len() as u64 + staging.stream_position()?;
    output.write_all(&header)?;
    index.sort_by(|a, b| (&a.name, a.seat).cmp(&(&b.name, b.seat)));
    for entry in index {
        staging.seek(SeekFrom::Start(entry.offset))?;
        if io::copy(&mut (&mut staging).take(entry.length), &mut output)? != entry.length {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "incomplete staged recording",
            ));
        }
    }
    output.flush()?;
    output.get_ref().sync_all()?;
    Ok((bytes, reads, copy_count))
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Adds `read`, what one seat's recording called `name` read, to `reads`: the union of the
/// seats' reads, or `None` when any seat's is unknown.
fn merge(reads: &mut Reads, name: &str, read: Option<BTreeSet<String>>) {
    match (reads.get_mut(name), read) {
        (None, read) => {
            reads.insert(name.to_owned(), read);
        }
        (Some(Some(known)), Some(read)) => known.extend(read),
        (Some(known), _) => *known = None,
    }
}

/// One recording's pack entry, where `json` is its messages as JSON text.
fn encode(recorded: &Recorded, json: Option<&[u8]>) -> Vec<u8> {
    let deflated;
    let (views, messages) = match (&recorded.messages, json) {
        (Ok(messages), Some(json)) => {
            deflated = miniz_oxide::deflate::compress_to_vec(json, DEFLATE_LEVEL);
            (views(messages), Ok(deflated.as_slice()))
        }
        (Err(why), _) => (0, Err(why.as_str())),
        (Ok(_), None) => unreachable!("a recording with messages comes with their JSON"),
    };
    postcard::to_stdvec(&Entry {
        name: &recorded.name,
        seat: recorded.seat.get(),
        views,
        messages,
    })
    .expect("a pack entry serializes")
}

/// How many `game-update` events `messages` holds.
fn views(messages: &[FixtureMessage]) -> u32 {
    let views = messages
        .iter()
        .filter(|m| matches!(m, FixtureMessage::Event { event, .. } if event == GAME_UPDATE))
        .count();
    u32::try_from(views).unwrap_or(u32::MAX)
}

/// The recordings in a pack's bytes, sorted by name and seat.
///
/// # Errors
///
/// When the bytes are not a pack of this version.
pub fn read(bytes: &[u8]) -> Result<Vec<Entry<'_>>, String> {
    let file: Contents = postcard::from_bytes(bytes).map_err(|e| format!("not a pack: {e}"))?;
    if file.version != VERSION {
        return Err(format!("a pack of version {}, not {VERSION}", file.version));
    }
    Ok(file.entries)
}

/// The messages of one recording in a pack.
///
/// # Errors
///
/// When it could not be recorded, or its bytes are not deflated messages.
pub fn messages(entry: &Entry) -> Result<Vec<FixtureMessage>, String> {
    let deflated = entry.messages.map_err(str::to_owned)?;
    let json = miniz_oxide::inflate::decompress_to_vec(deflated)
        .map_err(|e| format!("{}: not deflated: {e}", entry.name))?;
    serde_json::from_slice(&json).map_err(|e| format!("{}: not messages: {e}", entry.name))
}

/// Sets the modification time of the pack at `path` to now, which [`prune`] reads as its last
/// use, unless it was set within [`MARK_EVERY`]. Nothing that fails here matters to the caller.
pub fn mark_used(path: &Path) {
    let stale = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|age| age > MARK_EVERY);
    if stale && let Ok(file) = File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// Deletes the packs in `dir` that are neither among the newest [`KEPT`] nor used within
/// [`KEPT_FOR`], and all but the newest [`MOST`], never `keep`, with their lock files and any
/// temporary file left by a build that died. Nothing that fails here matters to the caller.
fn prune(dir: &Path, keep: &Path) {
    let Ok(listing) = fs::read_dir(dir) else {
        return;
    };
    let mut packs = Vec::new();
    for entry in listing.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("recordings-") {
            continue;
        }
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if extension == "bin" {
            let written = entry.metadata().and_then(|m| m.modified()).ok();
            packs.push((path == keep, written, path));
        } else if extension == "tmp" && !name.contains(&format!(".{}.", std::process::id())) {
            // A build in another process may still be writing it: only one more than a day
            // old is a dead build's.
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86_400);
            if old {
                let _ = fs::remove_file(path);
            }
        }
    }
    // The pack just built first, then the newest.
    packs.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    for (at, (_, written, path)) in packs.into_iter().enumerate() {
        let recent = written
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age <= KEPT_FOR);
        if at < KEPT || (at < MOST && recent) {
            continue;
        }
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("lock"));
        let _ = fs::remove_file(reuse::path(&path));
    }
}
