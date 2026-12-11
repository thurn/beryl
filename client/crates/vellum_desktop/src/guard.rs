//! Protecting the launch against a version that crashes. A new library that aborts or takes
//! the process down with a driver crash kills the host with it, so the next launch, not the
//! library, decides what to run. It runs before the window opens:
//!
//! - A `pending` version in `update/current.json` was being tried when the process ended, since
//!   a swap clears `pending` only after the new version has drawn for ten seconds. It is added to
//!   `bad`, `pending` is cleared, and `current` runs.
//! - Each launch is logged in `update/launches.json` and marked once it has run for one
//!   minute or ended cleanly. When the last three launches each crashed before that, on any
//!   version, the launch runs `previous`; after three more, the seed.
//! - A version in `bad` is never run. The seed is the last resort and runs even then.
//! - A newer version the updater accepted and finished downloading in an earlier run, but never
//!   swapped to (the player was in a game, or quit before reaching the start screen), runs on
//!   trial in place of `current`: it is written as `pending`, as a swap writes it, so the host
//!   makes it current once it has drawn for ten seconds and a crash marks it bad
//!   ([`Guarded::fallback`] is what runs if it cannot even be loaded).
//! - `--channel` on the command line writes the release channel into `current.json`.
//!
//! The files are behind the [`Disk`] trait and the time is an argument, so that tests follow
//! the rules without a real folder or clock.

use std::fs::File;
use std::time::Duration;

use vellum_update::{Choice, Current, Launch, Launches, Reason, Seed, Version, select};

use crate::library::Validator;

/// How many launches in a row that crashed early make the next one fall back a step: to
/// `previous` after this many, to the seed after twice as many.
pub const CRASHES: usize = 3;

/// How long a process must survive before an unclean exit stops counting as an early crash.
pub const CRASH_WINDOW: Duration = Duration::from_mins(1);

/// The files the guard reads and writes.
pub trait Disk {
    /// `current.json`, as [`Current::read`] gives it.
    fn read_current(&self) -> Result<Option<Current>, String>;
    /// Holds the writer lock while a launch changes the file. In-memory tests need no file.
    fn lock_current(&self) -> Result<Option<File>, String> {
        Ok(None)
    }
    /// Writes `current.json` atomically.
    fn write_current(&mut self, current: &Current) -> Result<(), String>;
    /// The launch log; empty when it is missing or unreadable.
    fn read_launches(&self) -> Launches;
    /// Writes the launch log atomically.
    fn write_launches(&mut self, launches: &Launches) -> Result<(), String>;
    /// Whether the version `sha` is complete on disk and runs with this host.
    fn version(&self, sha: &str) -> Version;
}

/// The seed version the installed app carries, as far as its manifest could be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeedFacts {
    /// The serial in its manifest, 0 when there is none.
    pub serial: u64,
    /// The commit its manifest names.
    pub sha: Option<String>,
}

/// What to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// The version in `update/versions/<sha>/`.
    Version(String),
    /// The seed.
    Seed,
}

/// What the guard decided, and what it noticed on the way, for the error log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guarded {
    pub run: Run,
    /// When this launch started, which names its entry in the launch log for [`observe`].
    pub started_ms: u64,
    pub notes: Vec<String>,
    /// When `run` is a downloaded version on trial at launch, what the launch would have run
    /// without it: the host runs this instead if the new version cannot be loaded.
    pub fallback: Option<Run>,
}

/// Decides what this launch, started at `now_ms`, runs, and records it: marks a version left
/// `pending` bad, writes `channel` when the command line gave one, and logs the launch.
pub fn guard(
    disk: &mut impl Disk,
    seed: &SeedFacts,
    channel: Option<&str>,
    now_ms: u64,
) -> Guarded {
    let mut notes = Vec::new();
    let mut read = disk.read_current();
    if channel.is_some()
        || read
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .is_some_and(|current| current.pending.is_some())
    {
        let lock = disk.lock_current();
        if lock.is_ok() {
            read = disk.read_current();
        }
        if let Err(error) = &lock {
            notes.push(format!("current.json could not be locked: {error}"));
        }
        update_current(disk, seed, channel, &mut read, lock.is_ok(), &mut notes);
    }

    let mut launches = disk.read_launches();
    let crashed = launches.crashed_in_a_row();
    let chosen = choose(disk, read, seed, crashed, &mut notes);
    let trial = if crashed < CRASHES {
        start_trial(disk, seed, &chosen, &mut notes)
    } else {
        None
    };
    let (run, fallback) = match trial {
        Some(sha) => (Run::Version(sha), Some(chosen)),
        None => (chosen, None),
    };
    launches.push(Launch {
        started_ms: now_ms,
        commit: match &run {
            Run::Version(sha) => Some(sha.clone()),
            Run::Seed => seed.sha.clone(),
        },
        seed: run == Run::Seed,
        ran: false,
    });
    if let Err(error) = disk.write_launches(&launches) {
        notes.push(format!("launches.json could not be written: {error}"));
    }
    Guarded {
        run,
        started_ms: now_ms,
        notes,
        fallback,
    }
}

/// The newer version to run on trial instead of `chosen`, if there is one, recorded as
/// `pending` in `current.json`. That is the version of [`Current::accepted`], when `chosen` is
/// the version `current.json` names (or the seed it names), the accepted serial is higher than
/// both the current version's and the seed's, and the version is not bad and is complete on
/// disk and runs with this host. Nothing runs on trial when `current.json` cannot be locked
/// or written, since a trial nobody recorded could never be marked bad after a crash.
fn start_trial(
    disk: &mut impl Disk,
    seed: &SeedFacts,
    chosen: &Run,
    notes: &mut Vec<String>,
) -> Option<String> {
    let names_chosen = |current: &Current| match chosen {
        Run::Version(sha) => *sha == current.current,
        Run::Seed => seed.sha.as_ref() == Some(&current.current),
    };
    let newer = |current: &Current| {
        let accepted = current.accepted.as_ref()?;
        (names_chosen(current)
            && accepted.sha != current.current
            && accepted.serial > current.serial.max(seed.serial)
            && vellum_update::is_name(&accepted.sha)
            && !current.is_bad(&accepted.sha)
            && current.pending.is_none())
        .then(|| accepted.sha.clone())
    };
    // Look before locking, so that an ordinary launch with nothing new takes no lock.
    let sha = newer(&disk.read_current().ok()??)?;
    if disk.version(&sha) != Version::Ready {
        return None;
    }
    let _lock = match disk.lock_current() {
        Ok(lock) => lock,
        Err(error) => {
            notes.push(format!(
                "current.json could not be locked, so {sha} does not run on trial: {error}"
            ));
            return None;
        }
    };
    let mut current = disk.read_current().ok()??;
    if newer(&current).as_ref() != Some(&sha) {
        return None;
    }
    current.pending = Some(sha.clone());
    if let Err(error) = disk.write_current(&current) {
        notes.push(format!(
            "current.json could not be written, so {sha} does not run on trial: {error}"
        ));
        return None;
    }
    notes.push(format!(
        "{sha} was downloaded in an earlier run and is tried in place of {}",
        current.current
    ));
    Some(sha)
}

/// After the version `sha` on trial at launch could not be loaded (`error`): marks it bad and
/// clears `pending`, as a swap that fails to load does, so that no later launch tries it.
pub fn abandon_trial(disk: &mut impl Disk, sha: &str, error: &str) {
    eprintln!("guard: {sha} could not be loaded and is marked bad: {error}");
    let _lock = disk.lock_current();
    let Ok(Some(mut current)) = disk.read_current() else {
        return;
    };
    if current.pending.as_deref() == Some(sha) {
        current.pending = None;
    }
    current.mark_bad(sha);
    if let Err(error) = disk.write_current(&current) {
        eprintln!("guard: current.json could not be written: {error}");
    }
}

/// Applies the pending crash and channel before version selection.
fn update_current(
    disk: &mut impl Disk,
    seed: &SeedFacts,
    channel: Option<&str>,
    read: &mut Result<Option<Current>, String>,
    can_write: bool,
    notes: &mut Vec<String>,
) {
    if let Ok(Some(current)) = read {
        let mut changed = false;
        if let Some(pending) = current.pending.take() {
            notes.push(format!(
                "{pending} was being tried when the app last ended; it is marked bad"
            ));
            current.mark_bad(&pending);
            changed = true;
        }
        if let Some(channel) = channel
            && current.channel != channel
        {
            channel.clone_into(&mut current.channel);
            changed = true;
        }
        if changed
            && can_write
            && let Err(error) = disk.write_current(current)
        {
            notes.push(format!("current.json could not be written: {error}"));
        }
    } else if let Some(channel) = channel
        && can_write
    {
        write_new(disk, seed, channel, notes);
    }
}

/// Records a clean exit or that the process survived the early crash window.
///
/// # Errors
///
/// When the launch log cannot be written.
pub fn observe(
    disk: &mut impl Disk,
    started_ms: u64,
    elapsed: Duration,
    clean_exit: bool,
) -> Result<(), String> {
    if clean_exit || elapsed >= CRASH_WINDOW {
        mark_ran(disk, started_ms)?;
    }
    Ok(())
}

fn mark_ran(disk: &mut impl Disk, started_ms: u64) -> Result<(), String> {
    let mut launches = disk.read_launches();
    if launches.mark_ran(started_ms) {
        disk.write_launches(&launches)?;
    }
    Ok(())
}

/// The version to run after `crashed` launches in a row crashed early.
fn choose(
    disk: &impl Disk,
    read: Result<Option<Current>, String>,
    seed: &SeedFacts,
    crashed: usize,
    notes: &mut Vec<String>,
) -> Run {
    let current = read.as_ref().ok().and_then(Option::as_ref).cloned();
    let usable = |sha: &str| {
        vellum_update::is_name(sha)
            && !current.as_ref().is_some_and(|current| current.is_bad(sha))
            && disk.version(sha) == Version::Ready
    };
    let previous = || {
        let previous = current.as_ref()?.previous.clone()?;
        usable(&previous).then_some(previous)
    };
    if crashed >= 2 * CRASHES {
        notes.push(format!(
            "the last {crashed} launches crashed; running the seed"
        ));
        return Run::Seed;
    }
    if crashed >= CRASHES {
        if let Some(previous) = previous() {
            notes.push(format!(
                "the last {crashed} launches crashed; running the previous version {previous}"
            ));
            return Run::Version(previous);
        }
        notes.push(format!(
            "the last {crashed} launches crashed and there is no previous version to run; \
             running the seed"
        ));
        return Run::Seed;
    }
    let seed_bad = seed
        .sha
        .as_deref()
        .is_some_and(|sha| current.as_ref().is_some_and(|current| current.is_bad(sha)));
    let seed_serial = Seed {
        serial: if seed_bad { 0 } else { seed.serial },
    };
    match select(read, &seed_serial, |sha| disk.version(sha)) {
        Choice::Current(current) => Run::Version(current.current),
        Choice::Seed(Reason::Bad) => {
            if let Some(previous) = previous() {
                notes.push(format!(
                    "the current version is marked bad; running the previous version {previous}"
                ));
                return Run::Version(previous);
            }
            notes.push("the current version is marked bad; running the seed".into());
            Run::Seed
        }
        Choice::Seed(reason) => {
            if seed_bad && let Some(previous) = previous() {
                notes.push(format!(
                    "the seed is marked bad; running the previous version {previous}"
                ));
                return Run::Version(previous);
            }
            // A `current.json` naming the seed itself has no version folder to find.
            let names_seed = current
                .as_ref()
                .is_some_and(|current| Some(&current.current) == seed.sha.as_ref());
            if !matches!(reason, Reason::NoFile) && !names_seed {
                notes.push(format!("running the seed version: {reason:?}"));
            }
            Run::Seed
        }
    }
}

/// Writes a `current.json` naming the seed, from `channel`, where there was none or it was
/// unreadable, so that `--channel` takes effect on a new install.
fn write_new(disk: &mut impl Disk, seed: &SeedFacts, channel: &str, notes: &mut Vec<String>) {
    let Some(sha) = seed.sha.clone() else {
        notes.push(format!(
            "the seed's manifest names no commit; channel {channel} is not written"
        ));
        return;
    };
    let current = Current::new(sha, seed.serial, channel.to_owned());
    if let Err(error) = disk.write_current(&current) {
        notes.push(format!("current.json could not be written: {error}"));
    }
}

/// The real files, validated through `validator`.
#[derive(Clone, Debug)]
pub struct Files {
    pub validator: Validator,
}

impl Disk for Files {
    fn read_current(&self) -> Result<Option<Current>, String> {
        Current::read(&self.validator.layout().current_file())
    }

    fn lock_current(&self) -> Result<Option<File>, String> {
        self.validator
            .layout()
            .lock_current()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn write_current(&mut self, current: &Current) -> Result<(), String> {
        current
            .write(&self.validator.layout().current_file())
            .map_err(|error| error.to_string())
    }

    fn read_launches(&self) -> Launches {
        Launches::read(&self.validator.layout().launches_file())
    }

    fn write_launches(&mut self, launches: &Launches) -> Result<(), String> {
        launches
            .write(&self.validator.layout().launches_file())
            .map_err(|error| error.to_string())
    }

    fn version(&self, sha: &str) -> Version {
        self.validator.version_status(sha)
    }
}

/// The time now in milliseconds since the Unix epoch, the launch log's clock.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
