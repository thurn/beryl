//! Swapping a seeded tree's Cargo target directories for the copy made beside it, while no
//! build in the tree runs (see `copy_from` in the parent module), and the directory beside the
//! tree that holds the copy until then.
//!
//! That directory also marks a seed that has not ended. It is made when the lease starts the
//! seed and set aside when the seed ends, so one that a daemon restart cut short is found by the
//! next daemon, which starts that seed again ([`super::Trees::resume_seeds`]). On 2026-11-20 a
//! release restarted the daemon seconds after `ignite start` leased a tree whose build the disk
//! loop had deleted. Its seed died with the old daemon, and the ticket's first `ignite test`
//! compiled about 320 crates from nothing, for 1,377 s.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::super::disk::profile_dirs;
use super::CARGO_LOCKS;

/// Where the copy for the tree at `to` is made before it replaces the tree's target
/// directories: a directory beside the tree, so that the copy is on the same volume (a clone
/// and a rename need that) and outside the tree's worktree, where `git status` would list it.
/// It holds `new/<dir>` for each copied directory and `old/<dir>` for each directory it
/// replaced, and is deleted when the seed ends.
pub(super) fn staging(to: &Path) -> PathBuf {
    let name = to
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    to.with_file_name(format!(".{name}.seeding"))
}

/// How often [`wait_for_seed_on_disk`] looks for the seed directory again.
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// Returns once no seed of the tree at `tree` is under way, judged by its seed directory
/// ([`staging`]), which the lease makes before it returns and sets aside when the seed ends. It
/// is for a process other than the daemon, such as a verb process, which cannot see the
/// daemon's marks and so cannot use [`super::wait_until_seeded`]. `Err` says why it stopped
/// waiting: the work was asked to stop, or the directory stayed past `limit`.
///
/// On 2026-11-20 an express landing ran its commands in a tree whose seed was still copying
/// another tree's build. Cargo holds its lock only while it compiles, so the seed swapped the
/// target directory in while cargo-nextest ran the tests. The run failed, and its report showed
/// the end of the donor tree's own express log, in which every test had passed. The next
/// landing ran test binaries built in the donor, whose compiled-in paths name the donor.
pub fn wait_for_seed_on_disk(tree: &Path, limit: Duration) -> Result<(), String> {
    let dir = staging(tree);
    if fs::symlink_metadata(&dir).is_err() {
        return Ok(());
    }
    let _waiting = crate::steps::waiting("this tree's build directories to be copied");
    let began = Instant::now();
    while fs::symlink_metadata(&dir).is_ok() {
        if crate::steps::stop_requested() {
            return Err("stopped waiting for this tree's seed: the work was asked to stop".into());
        }
        if began.elapsed() > limit {
            return Err(format!(
                "{} is still there after {} s, so a seed of this tree has not ended",
                dir.display(),
                limit.as_secs()
            ));
        }
        std::thread::sleep(LOOK_EVERY);
    }
    Ok(())
}

/// Every profile directory the tree at `to` has in `own`, and every one the donor at `from`
/// has in `dirs`, at the same place in the tree: the directories whose Cargo locks a build in
/// the tree would take, now or once the copy is in place.
pub(super) fn tree_profiles(
    from: &Path,
    to: &Path,
    own: &[String],
    dirs: &[String],
) -> Vec<PathBuf> {
    let mut profiles: Vec<PathBuf> = own
        .iter()
        .flat_map(|dir| profile_dirs(&to.join(dir)))
        .collect();
    for dir in dirs {
        for profile in profile_dirs(&from.join(dir)) {
            if let Ok(relative) = profile.strip_prefix(from) {
                profiles.push(to.join(relative));
            }
        }
    }
    profiles.sort();
    profiles.dedup();
    profiles
}

/// Holds Cargo's lock files in each of `profiles` exclusively, creating any that is missing,
/// so that no build in the tree runs while its target directories are swapped. `None` when a
/// build holds one now.
pub(super) fn tree_locks(profiles: &[PathBuf]) -> io::Result<Option<Vec<File>>> {
    let mut held = Vec::new();
    for profile in profiles {
        fs::create_dir_all(profile)?;
        for name in CARGO_LOCKS {
            let file = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(profile.join(name))?;
            match file.try_lock() {
                Ok(()) => held.push(file),
                Err(fs::TryLockError::WouldBlock) => return Ok(None),
                Err(fs::TryLockError::Error(error)) => return Err(error),
            }
        }
    }
    Ok(Some(held))
}

/// The name a seed's directory is renamed to when the seed ends, so that deleting what it
/// holds (the tree's replaced build, which can be hundreds of thousands of files) neither
/// holds up the tree's builds nor collides with the tree's next seed. Every name starting with
/// [`discarded_prefix`] is deleted when the daemon starts and swept periodically by tree
/// maintenance.
fn discarded(staging: &Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let name = staging
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    staging.with_file_name(format!("{}{name}-{nanos}", discarded_prefix()))
}

/// The start of the name of every set-aside seed directory.
pub(super) fn discarded_prefix() -> &'static str {
    ".discarded"
}

/// Renames the seed directory `staging` aside, if it is there, and returns where it went, for
/// deletion with [`delete`] once nothing waits on the seed.
pub(super) fn set_aside(staging: &Path) -> io::Result<Option<PathBuf>> {
    if fs::symlink_metadata(staging).is_err() {
        return Ok(None);
    }
    let to = discarded(staging);
    fs::rename(staging, &to)?;
    Ok(Some(to))
}

/// How many times [`remove`] tries `fs::remove_dir_all` when a transient error such as
/// `DirectoryNotEmpty` interrupts deletion.
const REMOVE_TRIES: u32 = 5;

/// Initial backoff between [`remove`] retries; doubles on each attempt.
const REMOVE_BACKOFF: Duration = Duration::from_millis(50);

/// Directories currently being deleted on a background thread, so that periodic sweeps do not
/// start a second deletion of a directory whose first deletion is still running.
static DELETING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn deleting() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    DELETING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Removes its path from [`DELETING`] when the background deletion thread finishes or panics.
struct DeletingGuard(PathBuf);

impl Drop for DeletingGuard {
    fn drop(&mut self) {
        deleting().remove(&self.0);
    }
}

/// Whether a `remove_dir_all` error is transient and worth retrying. On macOS APFS, unlinking
/// entries while `readdir` walks a large directory can skip an entry and fail `rmdir` with
/// `DirectoryNotEmpty` (os error 66); a retry deletes what was left and succeeds.
fn is_transient_remove_error(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::ResourceBusy | io::ErrorKind::Interrupted
    )
}

/// Removes `path` recursively, treating a missing path as already removed and retrying
/// transient errors such as `DirectoryNotEmpty` with exponential backoff.
pub(super) fn remove(path: &Path) -> io::Result<()> {
    remove_with(
        path,
        REMOVE_TRIES,
        REMOVE_BACKOFF,
        |p| fs::remove_dir_all(p),
        std::thread::sleep,
    )
}

pub(super) fn remove_with<R, S>(
    path: &Path,
    tries: u32,
    initial_backoff: Duration,
    mut remove_dir_all: R,
    mut sleep: S,
) -> io::Result<()>
where
    R: FnMut(&Path) -> io::Result<()>,
    S: FnMut(Duration),
{
    let mut attempt = 0;
    let mut backoff = initial_backoff;
    loop {
        attempt += 1;
        match remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if attempt < tries && is_transient_remove_error(&error) => {
                sleep(backoff);
                backoff = backoff.saturating_mul(2);
            }
            Err(error) => return Err(error),
        }
    }
}

/// Deletes `dir` on a thread of its own if no deletion of `dir` is already running.
pub(super) fn delete(dir: PathBuf) {
    let _ = spawn_delete(dir);
}

/// Starts a background thread to delete `dir`, returning its handle, or `None` if another
/// thread is already deleting `dir`.
pub(super) fn spawn_delete(dir: PathBuf) -> Option<JoinHandle<()>> {
    if !deleting().insert(dir.clone()) {
        return None;
    }
    Some(std::thread::spawn(move || {
        let _guard = DeletingGuard(dir.clone());
        if let Err(error) = remove(&dir) {
            eprintln!("ignite: {} not deleted: {error}", dir.display());
        }
    }))
}

/// Empties the seed directory `staging` before a copy is made in it: what an earlier seed of
/// the tree left there is set aside and deleted on another thread.
pub(super) fn clear(staging: &Path) -> io::Result<()> {
    if let Some(left) = set_aside(staging)? {
        delete(left);
    }
    fs::create_dir_all(staging)
}

/// Moves the copied directory `new` to `to`. Cargo creates a target directory and its
/// `CACHEDIR.TAG` before it waits for its lock, so a build that starts while the tree's own
/// directory is moved away can make `to` again before the copy is moved in, and the rename
/// then failed with "Directory not empty" (os error 66). Whatever is at `to` is moved under
/// `old` first, each time, until the rename succeeds or has failed [`SWAP_TRIES`] times.
pub(super) fn swap_in(new: &Path, to: &Path, old: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        tries += 1;
        if fs::symlink_metadata(to).is_ok() {
            move_dir(to, &old.join(format!("made-during-seed-{tries}")))?;
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        match fs::rename(new, to) {
            Err(error) if tries < SWAP_TRIES && taken(&error) => {}
            result => return result,
        }
    }
}

/// How often [`swap_in`] tries to move the copy in.
const SWAP_TRIES: u32 = 5;

/// Whether a rename failed because something is at the target: "Directory not empty" on macOS,
/// and "Access is denied" or "Cannot create a file when that file already exists" on Windows.
fn taken(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::DirectoryNotEmpty
            | io::ErrorKind::AlreadyExists
            | io::ErrorKind::PermissionDenied
    )
}

/// Renames the directory `from` to `to`, creating `to`'s parent. A missing `from` is no error.
pub(super) fn move_dir(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(from).is_err() {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(from, to)
}
