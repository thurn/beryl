//! Protecting the launch against a version that crashes. A new library that aborts or takes
//! the process down with a driver crash kills the host with it, so the next launch, not the
//! library, decides what to run. It runs before the window opens:
//!
//! - A `pending` version in `update/current.json` was being tried when the process ended, since
//!   a swap clears `pending` only after the new version has drawn for ten seconds. It is added to
//!   `bad`, `pending` is cleared, and `current` runs.
//! - Each launch is logged in `update/launches.json` and marked once it has run for ten
//!   seconds or ended cleanly. When the last three launches each crashed before that, on any
//!   version, the launch runs `previous`; after three more, the seed.
//! - A version in `bad` is never run. The seed is the last resort and runs even then.
//! - `--channel` on the command line writes the release channel into `current.json`.
//!
//! The files are behind the [`Disk`] trait and the time is an argument, so that tests follow
//! the rules without a real folder or clock.

use beryl_update::{Choice, Current, Launch, Launches, Reason, Seed, Version, select};

use crate::library::Validator;

/// How many launches in a row that crashed early make the next one fall back a step: to
/// `previous` after this many, to the seed after twice as many.
pub const CRASHES: usize = 3;

/// How long, in milliseconds, a launch runs before it counts as one that did not crash early.
/// The same ten seconds a swapped-to version is on trial for.
pub const RAN_MS: u64 = 10_000;

/// The files the guard reads and writes.
pub trait Disk {
    /// `current.json`, as [`Current::read`] gives it.
    fn read_current(&self) -> Result<Option<Current>, String>;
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
    /// When this launch started, which names its entry in the launch log for [`mark_ran`].
    pub started_ms: u64,
    pub notes: Vec<String>,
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
    if let Ok(Some(current)) = &mut read {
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
        if changed && let Err(error) = disk.write_current(current) {
            notes.push(format!("current.json could not be written: {error}"));
        }
    } else if let Some(channel) = channel {
        write_new(disk, seed, channel, &mut notes);
    }

    let mut launches = disk.read_launches();
    let crashed = launches.crashed_in_a_row();
    let run = choose(disk, read, seed, crashed, &mut notes);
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
    }
}

/// Records that the launch started at `started_ms` has run for [`RAN_MS`] or ended cleanly,
/// so that it does not count as a crash.
///
/// # Errors
///
/// When the launch log cannot be written.
pub fn mark_ran(disk: &mut impl Disk, started_ms: u64) -> Result<(), String> {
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
        beryl_update::is_name(sha)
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
    let seed_serial = Seed {
        serial: seed.serial,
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
