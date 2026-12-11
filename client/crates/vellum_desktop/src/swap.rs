//! Changing the running game library for another version while the window stays open.
//!
//! The library asks for a swap with a `SWAP` request naming a commit whose version is fully
//! downloaded in `update/versions/<commit>/`. Between frames, on the main thread, the host
//! asks the old client for its handoff (the state the next version resumes from), writes the
//! commit as `pending` in `update/current.json`, closes the old client, raises the wake
//! generation so that the old library's late wakes are ignored, loads the new library from its
//! own folder, starts a client of it with the handoff and gives it the window. The window is
//! not touched in between, so the last frame the old library presented stays on screen.
//!
//! A version the launch guard started on trial (`crate::guard`), a download an earlier run never
//! swapped to, is on trial from the first frame in the same way, and the version to return to
//! is the one `current.json` names, or the seed.
//!
//! The new version stays on trial until it has drawn for [`TRIAL_NS`] without failing. Then
//! it becomes `current`, the old one `previous`, and `pending` is cleared. Its serial becomes
//! the higher of its folder's manifest serial and the serial the updater accepted for its
//! commit (`Current::accepted`). If it fails to load, start or draw, its commit is added to
//! `bad` and `pending` is cleared. The host tries to resume with the version that ran before,
//! then with the previous download or the seed. A `RELOAD` request (the GPU device was lost)
//! starts the running version again with the same sequence and changes nothing on disk.
//!
//! The library's calls are behind the [`Library`] trait, so that tests can follow the
//! sequence without a real library.

use std::path::Path;

use vellum_update::manifest::parse;
use vellum_update::verify::read_anchored_file;
use vellum_update::{Current, Layout, is_name};

use crate::library::{LIBRARY, Located, SeedAnchor, Source, seed_facts};

/// How long, in nanoseconds of the host's clock, a new version draws without failing before it
/// becomes the current one.
pub const TRIAL_NS: u64 = 10_000_000_000;

/// The channel written to a `current.json` the host creates. The manifest names none.
const CHANNEL: &str = "public";

/// What the library asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Run the version built from this commit.
    Swap(String),
    /// Start the running version again.
    Reload,
}

/// The calls a swap makes into libraries and their clients.
pub trait Library {
    /// A loaded library, whose interface version has been checked.
    type Loaded;
    /// A started client of a library.
    type Client;

    /// `vellum_client_handoff`: the bytes the next client resumes from, or `None` when the
    /// client has failed or gives none.
    fn handoff(&mut self, client: &mut Self::Client) -> Option<Vec<u8>>;
    /// `vellum_client_close`. The client is not called again.
    fn close(&mut self, client: &mut Self::Client);
    /// Raises the wake generation and returns the new one.
    fn advance(&mut self) -> u64;
    /// Validates and loads the library of `version`, refusing one that fails pre-load
    /// verification, whose interface major is not the host's, or whose `vellum_build_info` names
    /// a commit other than its verified manifest's.
    fn load(&mut self, version: &Version) -> Result<Self::Loaded, String>;
    /// `vellum_client_new` with the window's current size and scale, the version's folder,
    /// `handoff` and `generation`.
    fn start(
        &mut self,
        loaded: Self::Loaded,
        version: &Version,
        handoff: Option<&[u8]>,
        generation: u64,
    ) -> Result<Self::Client, String>;
    /// Gives the client the window (`vellum_client_surface_window`), or an offscreen target.
    fn attach(&mut self, client: &mut Self::Client) -> Result<(), String>;
    /// Whether the client has failed (`vellum_client_status`).
    fn failed(&mut self, client: &mut Self::Client) -> bool;
}

/// A version the host can run: where it comes from, its library and files, and the commit it
/// was built from when that is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub source: Source,
    pub located: Located,
    pub commit: Option<String>,
}

/// The swaps of one window: which version runs, and the one on trial.
pub struct Swapper {
    layout: Layout,
    running: Version,
    seed: Option<SeedAnchor>,
    trial: Option<Trial>,
}

/// A version that has started and has not yet drawn for [`TRIAL_NS`].
struct Trial {
    /// The commit swapped to, or `None` for a reload, which is never written to disk.
    commit: Option<String>,
    /// The version to start again if this one fails.
    previous: Version,
    /// When the swap was asked for, or `None` for a version on trial since launch.
    asked: Option<u64>,
    /// When the new client drew its first frame.
    first_frame: Option<u64>,
}

/// A start that failed: why, and the handoff to start the previous version with.
struct Failed {
    error: String,
    handoff: Option<Vec<u8>>,
}

impl Swapper {
    /// The swaps under the data folder whose layout is `layout`, starting from `running`. When
    /// `current.json` has `running` as its `pending` version, the launch guard started it on
    /// trial, and it is on trial from the first frame.
    pub fn new(layout: Layout, running: Version, seed: Option<SeedAnchor>) -> Swapper {
        let mut swapper = Swapper {
            layout,
            running,
            seed,
            trial: None,
        };
        swapper.trial = swapper.launch_trial();
        swapper
    }

    /// The trial of the running version, when the launch guard started it as `pending`: the
    /// version to return to is the one `current.json` names, when its folder is there, and
    /// otherwise the seed. Without a pending trial recorded in `current.json`, nothing is on
    /// trial.
    fn launch_trial(&self) -> Option<Trial> {
        let Source::Version(sha) = &self.running.source else {
            return None;
        };
        let current = Current::read(&self.layout.current_file()).ok()??;
        if current.pending.as_ref() != Some(sha) {
            return None;
        }
        let named = &current.current;
        let folder = is_name(named) && named != sha && self.layout.version(named).is_dir();
        let previous = match self.seed_version() {
            Some(seed) if !folder => seed,
            _ => self.downloaded(named),
        };
        Some(Trial {
            commit: Some(sha.clone()),
            previous,
            asked: None,
            first_frame: None,
        })
    }

    /// Whether a version is on trial, during which the host keeps asking for frames so that
    /// the trial measures drawing.
    pub fn on_trial(&self) -> bool {
        self.trial.is_some()
    }

    /// Whether a version is on trial and has not yet drawn a frame.
    pub fn awaiting_first_frame(&self) -> bool {
        self.trial
            .as_ref()
            .is_some_and(|trial| trial.first_frame.is_none())
    }

    /// Carries out `kind`, asked for at `now`, replacing `client`. An error means no version
    /// could be started again, and the host must end.
    pub fn request<L: Library + ?Sized>(
        &mut self,
        library: &mut L,
        client: &mut L::Client,
        kind: Kind,
        now: u64,
    ) -> Result<(), String> {
        let commit = match kind {
            Kind::Reload => {
                if let Source::Version(sha) = &self.running.source
                    && Current::read(&self.layout.current_file())?
                        .is_some_and(|current| current.is_bad(sha))
                {
                    return Err(format!(
                        "the device was lost and version {sha} is marked bad"
                    ));
                }
                None
            }
            Kind::Swap(commit) => {
                if !is_name(&commit) {
                    eprintln!("swap: {commit:?} is not a version's name; not swapped");
                    return Ok(());
                }
                if self.trial.is_some() || self.running.commit.as_deref() == Some(&commit) {
                    eprintln!("swap: {commit} is already running or on trial; not swapped");
                    return Ok(());
                }
                Some(commit)
            }
        };
        let target = commit
            .as_deref()
            .map_or_else(|| self.running.clone(), |commit| self.downloaded(commit));
        if let Some(commit) = &commit {
            match Current::read(&self.layout.current_file()) {
                Ok(Some(current)) if current.is_bad(commit) => {
                    eprintln!("swap: {commit} is marked bad; skipping swap");
                    return Ok(());
                }
                Err(error) => {
                    eprintln!("swap: could not check the bad list for {commit}: {error}");
                    return Ok(());
                }
                Ok(_) => {}
            }
        }
        let handoff = library.handoff(client);
        if let Some(commit) = &commit {
            match self.write(|current| {
                if current.is_bad(commit) {
                    return false;
                }
                current.pending = Some(commit.clone());
                true
            }) {
                Ok(true) => {}
                Ok(false) => {
                    eprintln!("swap: {commit} is marked bad; skipping swap");
                    return Ok(());
                }
                Err(error) => {
                    eprintln!("swap: could not record a trial of {commit}: {error}");
                    return Ok(());
                }
            }
        }
        library.close(client);
        let result = start(library, client, &target, handoff);
        // A reload during a swap's trial keeps that trial: the swapped-to version is still the
        // one that must draw for the whole time, and the one to return to is unchanged.
        let (commit, previous) = match self.trial.take() {
            Some(trial) if commit.is_none() => (trial.commit, trial.previous),
            _ => (commit, self.running.clone()),
        };
        match result {
            Ok(()) => {
                self.running = target;
                self.trial = Some(Trial {
                    commit,
                    previous,
                    asked: Some(now),
                    first_frame: None,
                });
                Ok(())
            }
            Err(failed) => {
                self.running = previous;
                self.fall_back(library, client, commit, failed)
            }
        }
    }

    /// Called after each frame call of `client`, with `drawn` the host's clock read after the
    /// call when it put a frame on screen, or `None` when it drew nothing or its draw or present
    /// was skipped. A failed client on trial is replaced by the previous version whether or not
    /// it drew. The trial is timed from the first frame drawn, and one that has drawn for
    /// [`TRIAL_NS`] since then becomes current at the next drawn frame. An error means no
    /// version could be started again.
    pub fn after_frame<L: Library + ?Sized>(
        &mut self,
        library: &mut L,
        client: &mut L::Client,
        drawn: Option<u64>,
    ) -> Result<(), String> {
        let Some(trial) = &mut self.trial else {
            return Ok(());
        };
        if library.failed(client) {
            let Some(trial) = self.trial.take() else {
                return Ok(());
            };
            let handoff = library.handoff(client);
            library.close(client);
            self.running = trial.previous;
            let failed = Failed {
                error: "the new version failed while drawing".into(),
                handoff,
            };
            return self.fall_back(library, client, trial.commit, failed);
        }
        let Some(now) = drawn else {
            return Ok(());
        };
        let first = *trial.first_frame.get_or_insert_with(|| {
            if let Some(asked) = trial.asked {
                let ms = now.saturating_sub(asked) / 1_000_000;
                let what = trial.commit.as_deref().unwrap_or("the reload");
                eprintln!("swap: {what} drew its first frame {ms} ms after the request");
            }
            now
        });
        if now.saturating_sub(first) < TRIAL_NS {
            return Ok(());
        }
        let Some(trial) = self.trial.take() else {
            return Ok(());
        };
        if let Some(commit) = trial.commit {
            let serial = serial(&self.running);
            let previous = trial.previous.commit.clone();
            let promoted = self.write(|current| {
                if current.is_bad(&commit) {
                    return false;
                }
                // A rollback is a manifest with a higher serial naming an older commit, whose
                // folder may still hold the older manifest. The updater recorded the serial it
                // accepted for the commit, and that one is the version's serial now.
                let accepted = current.accepted_serial(&commit);
                let old = std::mem::replace(&mut current.current, commit.clone());
                let usable =
                    |sha: &String| !sha.is_empty() && sha != &commit && !current.is_bad(sha);
                current.previous = previous
                    .or(Some(old))
                    .filter(usable)
                    .or_else(|| current.previous.clone().filter(usable));
                current.pending = None;
                if let Some(serial) = serial.max(accepted) {
                    current.serial = serial;
                }
                true
            });
            match promoted {
                Ok(true) => {}
                Ok(false) => {
                    let handoff = library.handoff(client);
                    library.close(client);
                    self.running = trial.previous;
                    let failed = Failed {
                        error: "the trial version was revoked".into(),
                        handoff,
                    };
                    return self.fall_back(library, client, Some(commit), failed);
                }
                Err(error) => {
                    eprintln!("swap: could not record {commit} as current: {error}");
                }
            }
        }
        Ok(())
    }

    /// After the swap to `commit` failed: marks it bad, clears `pending` and starts the running
    /// version again with `failed.handoff`, or tries another recovery version. A reload that
    /// failed is not retried.
    fn fall_back<L: Library + ?Sized>(
        &mut self,
        library: &mut L,
        client: &mut L::Client,
        commit: Option<String>,
        failed: Failed,
    ) -> Result<(), String> {
        let Some(commit) = commit else {
            return Err(format!("the reload failed: {}", failed.error));
        };
        eprintln!("swap: {commit} failed and is marked bad: {}", failed.error);
        if let Err(error) = self.write(|current| {
            current.pending = None;
            current.mark_bad(&commit);
            true
        }) {
            eprintln!("swap: could not record the failure of {commit}: {error}");
        }
        let current = Current::read(&self.layout.current_file()).ok().flatten();
        let usable = |sha: &str| !current.as_ref().is_some_and(|current| current.is_bad(sha));
        let previous = current
            .as_ref()
            .and_then(|current| current.previous.as_deref())
            .filter(|sha| is_name(sha) && *sha != commit && usable(sha))
            .filter(|sha| self.running.commit.as_deref() != Some(*sha));
        let running = self.running.clone();
        let try_running = running.commit.as_deref().is_none_or(usable);
        let candidates = try_running
            .then_some(running.clone())
            .into_iter()
            .chain(previous.map(|sha| self.downloaded(sha)))
            .chain(if let Source::Seed(_) = running.source {
                (!try_running).then_some(running)
            } else {
                self.seed_version()
            });
        let mut handoff = failed.handoff;
        let mut errors = Vec::new();
        for candidate in candidates {
            match start(library, client, &candidate, handoff) {
                Ok(()) => {
                    self.running = candidate;
                    return Ok(());
                }
                Err(again) => {
                    errors.push(again.error);
                    handoff = again.handoff;
                }
            }
        }
        Err(format!(
            "the swap to {commit} failed ({}); no recovery version could start{}",
            failed.error,
            if errors.is_empty() {
                String::new()
            } else {
                format!(": {}", errors.join(", "))
            },
        ))
    }

    /// The seed the installed app carries, when the host knows where it is.
    fn seed_version(&self) -> Option<Version> {
        self.seed.clone().map(|anchor| Version {
            located: Located {
                library: anchor.library_dir.join(LIBRARY),
                version_dir: Some(anchor.version_dir.clone()),
            },
            commit: seed_facts(&anchor).sha,
            source: Source::Seed(anchor),
        })
    }

    fn downloaded(&self, commit: &str) -> Version {
        let dir = self.layout.version(commit);
        Version {
            source: Source::Version(commit.to_owned()),
            located: Located {
                library: dir.join(LIBRARY),
                version_dir: Some(dir),
            },
            commit: Some(commit.to_owned()),
        }
    }

    /// Changes the latest `current.json` under the writer lock and writes it before returning.
    /// When the closure refuses a change, returns `Ok(false)`.
    fn write(&self, change: impl FnOnce(&mut Current) -> bool) -> Result<bool, String> {
        let _lock = self
            .layout
            .lock_current()
            .map_err(|error| error.to_string())?;
        let path = self.layout.current_file();
        let mut current = Current::read(&path)?.unwrap_or_else(|| {
            Current::new(
                self.running.commit.clone().unwrap_or_default(),
                serial(&self.running).unwrap_or(0),
                CHANNEL.into(),
            )
        });
        if !change(&mut current) {
            return Ok(false);
        }
        if current.current.is_empty() {
            return Err("the running version's commit is unknown".into());
        }
        current
            .write(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(true)
    }
}

/// The serial in the manifest of `version`, read without following symbolic links or reparse
/// points, if it has a readable one.
fn serial(version: &Version) -> Option<u64> {
    let dir = version.located.version_dir.as_ref()?;
    let bytes = read_anchored_file(dir, Path::new(vellum_update::paths::MANIFEST)).ok()?;
    parse(&bytes).ok().map(|manifest| manifest.serial)
}

/// Starts a client of `version` in place of the closed `client`: raises the wake generation,
/// loads the library, starts the client with `handoff` and gives it the window. When the new
/// client started but could not take the window, the handoff to fall back with is taken from it,
/// if it can still give one, since it may have changed state after taking the first.
fn start<L: Library + ?Sized>(
    library: &mut L,
    client: &mut L::Client,
    version: &Version,
    handoff: Option<Vec<u8>>,
) -> Result<(), Failed> {
    let generation = library.advance();
    let loaded = match library.load(version) {
        Ok(loaded) => loaded,
        Err(error) => return Err(Failed { error, handoff }),
    };
    let mut started = match library.start(loaded, version, handoff.as_deref(), generation) {
        Ok(started) => started,
        Err(error) => return Err(Failed { error, handoff }),
    };
    if let Err(error) = library.attach(&mut started) {
        let handoff = library.handoff(&mut started);
        library.close(&mut started);
        return Err(Failed { error, handoff });
    }
    *client = started;
    Ok(())
}

/// The `commit` field of `vellum_build_info`'s JSON object, read without a JSON parser, which
/// the host does not link.
pub fn build_commit(info: &str) -> Option<String> {
    let after = &info[info.find("\"commit\"")? + "\"commit\"".len()..];
    let value = after.trim_start().strip_prefix(':')?.trim_start();
    let value = value.strip_prefix('"')?;
    Some(value[..value.find('"')?].to_owned())
}

/// Whether the commit a library reports, `reported`, is the folder name `folder` it was loaded
/// from. Either may be a prefix of the other, of at least seven characters.
pub fn same_commit(reported: &str, folder: &str) -> bool {
    let shorter = reported.len().min(folder.len());
    shorter >= 7 && reported[..shorter].eq_ignore_ascii_case(&folder[..shorter])
}

#[cfg(test)]
#[path = "swap_tests.rs"]
mod tests;
