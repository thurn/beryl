//! The record of a running build: the result that requests joined to it wait for, and the
//! guard that frees its output directories however the build ends.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::Duration;

use ignite_core::ids::InputHash;
use ignite_core::time::Timestamp;
use ignite_core::traits::BuildResult;

use super::store::Change;
use super::{BuildManager, Request, State, lock};
use crate::steps::{Activity, Kind};

/// How often a request waiting on another build checks whether its own work was asked to stop.
pub(super) const STOP_RECHECK: Duration = Duration::from_millis(250);

/// One running build that other requests can wait for, and the outputs it reserves.
pub(super) struct Flight {
    pub(super) outputs: Vec<String>,
    owner: Option<String>,
    pub(super) progress: Arc<BuildProgress>,
    /// The work that started the build when that work only guesses at what a tree's holder
    /// will need ([`is_prebuild`]), which a holder's own build may stop.
    pub(super) guess: Option<Arc<Activity>>,
    result: Mutex<Option<BuildResult>>,
    adopted: bool,
    done: Condvar,
}

impl Flight {
    pub(super) fn new(
        outputs: Vec<String>,
        owner: Option<String>,
        activity: Option<&Arc<Activity>>,
    ) -> Self {
        Self {
            outputs,
            owner,
            progress: Arc::new(BuildProgress::new(activity)),
            guess: activity.filter(|owner| is_prebuild(owner)).cloned(),
            result: Mutex::default(),
            adopted: false,
            done: Condvar::new(),
        }
    }

    pub(super) fn adopted(outputs: Vec<String>, owner: String) -> Self {
        Self {
            adopted: true,
            ..Self::new(outputs, Some(owner), None)
        }
    }

    pub(super) fn describe(&self, request: &Request) -> String {
        let mut description = format!("the build of {} in {}", request.product, request.tree);
        if let Some(owner) = &self.owner {
            use std::fmt::Write as _;
            let _ = write!(description, " ({owner})");
        }
        description
    }

    /// Frees resources for a build the tree's holder actually requested.
    pub(super) fn stop_guess(&self, held: &Request, requested: &Request) {
        if let Some(guess) = &self.guess
            && !guess.stop_requested()
            && guess.request_stop().is_ok()
        {
            eprintln!(
                "ignite: stopped {} so that {} builds first",
                self.describe(held),
                requested.product
            );
        }
    }

    /// Waits for the build's result. Returns `None` once `stopped` is true, which is asked every
    /// [`STOP_RECHECK`], so a request whose work is stopped does not wait for the whole build.
    pub(super) fn wait(&self, stopped: &dyn Fn() -> bool) -> Option<BuildResult> {
        let mut result = lock(&self.result);
        loop {
            if let Some(finished) = result.as_ref() {
                if self.adopted && matches!(finished, BuildResult::Built { .. }) {
                    // The requester that started this build went away with the old daemon.
                    // Let the first waiter report its cost, once.
                    return result.replace(BuildResult::Current);
                }
                return Some(finished.clone());
            }
            if stopped() {
                return None;
            }
            result = self
                .done
                .wait_timeout(result, STOP_RECHECK)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn finish(&self, result: BuildResult) {
        lock(&self.progress.observed).finished = true;
        *lock(&self.result) = Some(match result {
            // For a live build, the owner reports the cost. Joined requests can proceed
            // with the same outputs without recording another build.
            BuildResult::Built { .. } if !self.adopted => BuildResult::Current,
            result => result,
        });
        self.done.notify_all();
    }
}

/// Evidence specific to a build reservation or supervised command. A waiter can still name
/// the owner after it disappears, but only a live owner can advance the stall clock.
pub(crate) struct BuildProgress {
    owner: Option<Weak<Activity>>,
    run: Option<crate::supervise::Run>,
    observed: Mutex<Observed>,
}

#[derive(Default)]
struct Observed {
    units: Option<GrowingFile>,
    output: Option<GrowingFile>,
    report: Option<(PathBuf, Option<String>)>,
    started: bool,
    finished: bool,
    last_at: Option<Timestamp>,
}

struct GrowingFile {
    path: PathBuf,
    bytes: u64,
}

impl GrowingFile {
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            bytes: 0,
        }
    }

    fn grew(&mut self) -> bool {
        let Ok(metadata) = std::fs::metadata(&self.path) else {
            return false;
        };
        let bytes = metadata.len();
        let grew = bytes > self.bytes;
        self.bytes = self.bytes.max(bytes);
        grew
    }
}

impl BuildProgress {
    fn new(owner: Option<&Arc<Activity>>) -> Self {
        Self {
            owner: owner.map(Arc::downgrade),
            run: None,
            observed: Mutex::default(),
        }
    }

    pub(crate) fn supervised(
        run: &crate::supervise::Run,
        spec: &crate::supervise::SpecFile,
    ) -> Self {
        let path = |key| {
            spec.env
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, path)| PathBuf::from(path))
        };
        let progress = Self {
            run: Some(run.clone()),
            ..Self::new(None)
        };
        if let Some(units) = path(super::UNITS_ENV) {
            progress.watch_units(&units);
        }
        progress.watch_output(&run.output_path());
        lock(&progress.observed).report =
            path(crate::supervise::PROGRESS_ENV).map(|path| (path, None));
        progress
    }

    pub(super) fn watch_units(&self, path: &Path) {
        let mut observed = lock(&self.observed);
        observed.units = Some(GrowingFile::new(path));
        observed.output = None;
    }

    pub(super) fn watch_output(&self, path: &Path) {
        let mut observed = lock(&self.observed);
        observed.output = Some(GrowingFile::new(path));
        observed.started = true;
    }

    pub(crate) fn last_at(&self, now: Timestamp) -> Option<Timestamp> {
        let mut observed = lock(&self.observed);
        if observed.finished
            || self.run.as_ref().is_some_and(|run| !run.is_running())
            || self
                .owner
                .as_ref()
                .is_some_and(|owner| owner.upgrade().is_none_or(|owner| owner.is_finished()))
        {
            return observed.last_at;
        }
        let started = std::mem::take(&mut observed.started);
        let output = observed.output.as_mut().is_some_and(GrowingFile::grew);
        let units = observed.units.as_mut().is_some_and(GrowingFile::grew);
        let reported = observed.report.as_mut().is_some_and(|(path, old)| {
            let line = crate::supervise::read_progress(path);
            if line.is_none() || line == *old {
                return false;
            }
            *old = line;
            true
        });
        if started || output || units || reported {
            observed.last_at = Some(now);
        }
        observed.last_at
    }
}

/// A build in progress: the output directories it holds and the flight that joiners wait on.
/// [`FlightGuard::finish`] ends it with the build's result. Dropped without that call, as when
/// the build panics, it frees the directories and ends the flight with a failure, so that no
/// later request waits on a build that no longer runs.
pub(super) struct FlightGuard<'a> {
    manager: &'a BuildManager,
    request: Request,
    hash: InputHash,
    flight: Arc<Flight>,
    finished: bool,
}

impl<'a> FlightGuard<'a> {
    pub(super) fn new(
        manager: &'a BuildManager,
        request: Request,
        hash: InputHash,
        flight: Arc<Flight>,
    ) -> Self {
        Self {
            manager,
            request,
            hash,
            flight,
            finished: false,
        }
    }

    pub(super) fn progress(&self) -> &BuildProgress {
        &self.flight.progress
    }

    pub(super) fn command_owner(&self) -> crate::trees::CommandOwner {
        crate::trees::CommandOwner::new(
            self.flight.describe(&self.request),
            self.flight.progress.clone(),
        )
    }

    /// Frees the output directories, removes the flight and ends its claim on the tree volume,
    /// in `state`. Returns the build's growth to remember when `built`.
    fn release(&self, state: &mut State, built: bool) -> Option<super::growth::Sample> {
        let key = (self.request.clone(), self.hash.clone());
        state.flights.remove(&key);
        state.release_room(&key, built)
    }

    /// Ends the build with `result`. `remember` says whether a failure is one the same inputs
    /// would repeat, so that later requests get it without building. What the tree now holds is
    /// stored before any joined request is woken.
    pub(super) fn finish(mut self, result: &BuildResult, remember: bool) {
        self.finished = true;
        let mut state = lock(&self.manager.state);
        let built = matches!(result, BuildResult::Built { .. });
        if let Some(sample) = self.release(&mut state, built) {
            self.manager
                .remember_growth(&mut state, &self.request, sample);
        }
        let request = &self.request;
        let change = match result {
            BuildResult::Built { .. } => {
                state.failed.remove(request);
                state.held.insert(request.clone(), self.hash.clone());
                Some(Change::Held)
            }
            BuildResult::Failed { output, .. } => {
                // A failed build may have rewritten part of its outputs, so the tree no longer
                // holds the last state that was built.
                state.held.remove(request);
                if remember {
                    let failure = (self.hash.clone(), output.clone());
                    state.failed.insert(request.clone(), failure);
                    Some(Change::Failed(output.clone()))
                } else {
                    Some(Change::NotHeld)
                }
            }
            BuildResult::Current => None,
        };
        if let Some(change) = change {
            self.manager.store_change(request, &self.hash, &change);
        }
        drop(state);
        self.flight.finish(result.clone());
        self.manager.ended.notify_all();
    }
}

impl Drop for FlightGuard<'_> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.release(&mut lock(&self.manager.state), false);
        let failed = self
            .manager
            .failure(&self.request.product, "the build stopped without a result");
        self.flight.finish(failed);
        self.manager.ended.notify_all();
    }
}

/// Whether `activity` builds products ahead of need: a tree's lease build, which builds every
/// prebuild product for the ticket that just leased it, or the idle build of a free tree. Such
/// a build is a guess. Once a command in the tree asks for a product, that command knows what
/// it needs, and the guess gives way to it.
pub(super) fn is_prebuild(activity: &Activity) -> bool {
    matches!(activity.kind(), Kind::Loop(name) if PREBUILDS.contains(&name.as_str()))
}

/// The names of the loops that build ahead of need.
pub(crate) const PREBUILDS: [&str; 2] = ["ignite-lease-prebuild", "ignite-idle-prebuild"];
