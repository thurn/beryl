//! Where a command's waiting time went, kept so that a review of slow landings can see it.
//!
//! A wait used to exist only while it lasted, as the text `ignite wait` printed. Its time went
//! into whatever step held it: a landing that waited ten minutes for a shell parked in its tree
//! before it could clean the tree's build outputs recorded those minutes as listing a family,
//! and the hub's records showed only a gap. Now each verb charges the time it spends waiting to
//! the innermost wait at each moment, sorted into a few causes ([`cause`]), and when the verb
//! finishes, the daemon sends one record per cause: verb `wait`, the cause as its family, and
//! the seconds as its wall time, under the verb's ticket, session and tree.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use ignite_core::ids::Handle;
use ignite_core::protocol::hub::{DiskAdmission, DiskObservation};
use ignite_core::time::Timestamp;

use super::{Activity, Kind, State, Stop, Wait, Work, current, lock};
use crate::build::BuildProgress;

/// The host's status reply while a managed build is in flight. The host records its
/// actual waits separately. Time spent compiling must not count as waiting.
pub(crate) const BUILDING_PREFIX: &str = "building ";

/// The seconds a piece of work has spent in each cause of waiting so far.
#[derive(Default)]
pub(super) struct Tally {
    since: Option<Timestamp>,
    by: BTreeMap<&'static str, f64>,
    min_free_bytes: Option<u64>,
    disk_admissions: Vec<DiskAdmission>,
    disk_refusals: Vec<DiskObservation>,
}

impl Tally {
    /// Charges the time since the last change to the innermost of `waits`, which are about to
    /// change. Call it before every change to an activity's waits.
    pub(super) fn charge(&mut self, waits: &[Wait], now: Timestamp) {
        if let (Some(since), Some(innermost)) = (self.since, waits.last())
            && !(innermost.mirrored && innermost.what.starts_with(BUILDING_PREFIX))
        {
            *self.by.entry(innermost.cause).or_default() += now.seconds_since(since).max(0.0);
        }
        self.since = Some(now);
    }
}

/// The cause a wait's text names. The texts come from the daemon's own wait sites, and a test
/// holds one example of each.
#[must_use]
pub fn cause(what: &str, cores: bool) -> &'static str {
    let has = |part: &str| what.contains(part);
    if cores || has(" cores") {
        "cores"
    } else if has("build directories to be copied") || has("a build directory copy") {
        "tree-copy"
    } else if has("before cleaning build outputs") || has("disk cleanup") {
        "tree-cleanup"
    } else if has("build slot") {
        "build-slot"
    } else if has("disk space") {
        "disk-space"
    } else if has("lease, which another landing holds") {
        "landing-tree"
    } else if has("lock") {
        "lock"
    } else {
        "other"
    }
}

/// Waiting for a reusable result costs differently from waiting for a directory
/// before starting another build. Record the decision where the manager makes it.
#[derive(Clone, Copy)]
pub(crate) enum BuildWait {
    Shared,
    Outputs,
    PrebuildOutputs,
}

impl BuildWait {
    pub(super) fn cause(self) -> &'static str {
        match self {
            Self::Shared => "shared-build",
            Self::Outputs => "build-outputs",
            Self::PrebuildOutputs => "lease-build",
        }
    }
}

/// When a verb ran and what it waited for.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishedVerb {
    pub verb: String,
    pub work: Work,
    pub handle: Option<Handle>,
    pub started: Timestamp,
    pub at: Timestamp,
    pub stop_requested: bool,
    /// Seconds by cause, each over zero, in name order.
    pub by: Vec<(&'static str, f64)>,
    /// Outer None means disk sampling was disabled, inner None means every probe failed.
    pub disk_minimum: Option<Option<u64>>,
    pub disk_admissions: Vec<DiskAdmission>,
    pub disk_refusals: Vec<DiskObservation>,
}

type Sink = Box<dyn Fn(FinishedVerb) + Send + Sync>;

static SINK: OnceLock<Sink> = OnceLock::new();

/// Sends completed verb timing to `sink`. The daemon sets it once, at start.
pub fn send_to(sink: Sink) {
    let _ = SINK.set(sink);
}

/// Takes the timing while the activity's state is locked, before ending it.
pub(super) fn finished(activity: &Activity, state: &mut State) -> Option<FinishedVerb> {
    let Kind::Verb(verb) = &activity.kind else {
        return None;
    };
    SINK.get()?;
    Some(snapshot(activity, state, verb))
}

fn snapshot(activity: &Activity, state: &mut State, verb: &str) -> FinishedVerb {
    let now = activity.clock.now();
    state.waited.charge(&state.waits, now);
    let by = std::mem::take(&mut state.waited.by)
        .into_iter()
        .filter(|(cause, s)| {
            *s >= 0.5 || (*cause == "disk-space" && !state.waited.disk_admissions.is_empty())
        })
        .collect();
    FinishedVerb {
        verb: verb.to_owned(),
        work: state.work.clone(),
        handle: state.handle.clone(),
        started: activity.started,
        at: now,
        stop_requested: state.stop == Stop::Asked,
        by,
        disk_minimum: activity
            .disk_probe
            .as_ref()
            .map(|_| state.waited.min_free_bytes),
        disk_admissions: std::mem::take(&mut state.waited.disk_admissions),
        disk_refusals: std::mem::take(&mut state.waited.disk_refusals),
    }
}

pub(super) fn emit(finished: FinishedVerb) {
    if let Some(sink) = SINK.get() {
        sink(finished);
    }
}

/// The blocking command's progress and when this wait first depended on it.
#[derive(Clone)]
pub(super) struct BuildBlocker {
    pub(super) progress: Arc<BuildProgress>,
    pub(super) since: Timestamp,
}

/// Progress from the blocking command supplies more information than the mirrored host wait text.
pub(crate) fn waiting_with_progress(
    what: &str,
    progress: Option<Arc<BuildProgress>>,
    build_wait: Option<BuildWait>,
) -> Waiting {
    Waiting {
        held: current().map(|activity| {
            let id = activity.push_wait(what, false, progress, build_wait);
            (activity, id)
        }),
    }
}

pub(super) type DiskProbe = dyn Fn() -> Option<u64> + Send + Sync;

pub(crate) fn observe_free_bytes(free: Option<u64>) {
    if let Some(activity) = current().filter(|activity| activity.disk_probe.is_some()) {
        lock(&activity.state).waited.observe_free_bytes(free);
    }
}

pub(crate) fn disk_admission(
    product: &str,
    free_bytes: u64,
    predicted_growth_bytes: u64,
    reserved_bytes: u64,
    measured_growth_bytes: Option<u64>,
) {
    if let Some(activity) = current().filter(|activity| activity.disk_probe.is_some()) {
        lock(&activity.state)
            .waited
            .disk_admissions
            .push(DiskAdmission {
                at: activity.clock.now(),
                product: product.to_owned(),
                free_bytes,
                predicted_growth_bytes,
                reserved_bytes,
                measured_growth_bytes,
            });
    }
}

pub(crate) fn disk_refusal(observation: impl FnOnce(Timestamp) -> DiskObservation) {
    if let Some(activity) = current().filter(|activity| activity.disk_probe.is_some()) {
        lock(&activity.state)
            .waited
            .disk_refusals
            .push(observation(activity.clock.now()));
    }
}

impl Tally {
    fn observe_free_bytes(&mut self, free: Option<u64>) {
        if let Some(free) = free {
            self.min_free_bytes = Some(self.min_free_bytes.map_or(free, |low| low.min(free)));
        }
    }
}

impl Activity {
    pub(super) fn sample_disk(&self, state: &mut State) {
        if let Some(probe) = &self.disk_probe {
            state.waited.observe_free_bytes(probe());
        }
    }

    #[cfg(test)]
    pub(crate) fn disk_test_snapshot(&self) -> FinishedVerb {
        let Kind::Verb(verb) = &self.kind else {
            panic!("expected a verb")
        };
        snapshot(self, &mut lock(&self.state), verb)
    }

    #[cfg(test)]
    pub(crate) fn waited_for(&self, cause: &str) -> Option<f64> {
        lock(&self.state).waited.by.get(cause).copied()
    }

    /// The blocking command and the last progress that can extend the watchdog deadline.
    pub(crate) fn build_wait(&self) -> Option<(String, Timestamp)> {
        let (what, blocker) = lock(&self.state)
            .waits
            .iter()
            .rev()
            .find_map(|wait| Some((wait.what.as_str(), wait.blocker.as_ref()?)))
            .map(|(what, blocker)| (what.to_owned(), blocker.clone()))?;
        // Sampling the owner after releasing the waiter's lock also works if they share
        // an activity, as with concurrent build requests from one verb.
        let at = blocker.progress.last_at(self.clock.now());
        Some((what, at.map_or(blocker.since, |at| at.max(blocker.since))))
    }
}

/// The guard [`super::waiting`] returns.
pub struct Waiting {
    pub(super) held: Option<(Arc<Activity>, u64)>,
}

impl Waiting {
    /// Names a new blocker without restarting the accounting clock of the same wait.
    pub(crate) fn update(
        &self,
        what: &str,
        progress: Option<&Arc<BuildProgress>>,
        build_wait: Option<BuildWait>,
    ) {
        let Some((activity, id)) = &self.held else {
            return;
        };
        let now = activity.clock.now();
        let mut state = lock(&activity.state);
        let state = &mut *state;
        let Some(index) = state.waits.iter().position(|wait| wait.id == *id) else {
            return;
        };
        match progress {
            Some(progress)
                if state.waits[index]
                    .blocker
                    .as_ref()
                    .is_none_or(|old| !Arc::ptr_eq(&old.progress, progress)) =>
            {
                state.waits[index].blocker = Some(BuildBlocker {
                    progress: Arc::clone(progress),
                    since: now,
                });
            }
            Some(_) => (),
            None => state.waits[index].blocker = None,
        }
        let cause = build_wait.map_or_else(|| cause(what, false), BuildWait::cause);
        let changed_text = state.waits[index].what != what;
        if changed_text || state.waits[index].cause != cause {
            state.waited.charge(&state.waits, now);
            state.waits[index].cause = cause;
        }
        if changed_text {
            what.clone_into(&mut state.waits[index].what);
            let line = format!("waiting for {what}");
            state
                .observers
                .retain(|observer| observer.send(line.clone()).is_ok());
        }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some((activity, id)) = self.held.take() {
            activity.pop_wait(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ignite_core::fakes::FakeClock;
    use ignite_core::time::Timestamp;

    use super::super::{Kind, Steps, Work, lock, waiting};
    use super::cause;

    /// Time inside a nested wait goes to the inner wait alone, so the causes add up to the
    /// time spent waiting, and a blocker renamed partway splits the wait between causes.
    #[test]
    fn a_verbs_waits_are_charged_to_the_innermost_cause() {
        let clock = Arc::new(FakeClock::new(Timestamp::from_millis(0)));
        let steps = Steps::new(clock.clone());
        let land = steps.begin(Kind::Verb("land".to_owned()), Work::default());
        let entered = land.enter();
        let outer = waiting("the landing-2 lease, which another landing holds");
        clock.advance(10.0);
        let inner = waiting("tail (PID 4) before cleaning build outputs in tree-04");
        clock.advance(600.0);
        inner.update(
            "a build directory copy before cleaning build outputs in tree-04",
            None,
            None,
        );
        clock.advance(20.0);
        drop(inner);
        clock.advance(5.0);
        drop(outer);
        clock.advance(100.0);
        drop(entered);
        let by = lock(&land.state).waited.by.clone();
        assert_eq!(
            by.into_iter().collect::<Vec<_>>(),
            [
                ("landing-tree", 15.0),
                ("tree-cleanup", 600.0),
                ("tree-copy", 20.0)
            ]
        );
    }

    #[test]
    fn each_wait_the_daemon_shows_has_a_cause() {
        let cases = [
            ("8 cores for idle work", "cores"),
            ("this tree's build directories to be copied", "tree-copy"),
            (
                "a build directory copy before cleaning build outputs in tree-04",
                "tree-copy",
            ),
            (
                "tail (PID 4) before cleaning build outputs in tree-04, leased to s",
                "tree-cleanup",
            ),
            ("checkout or disk cleanup in tree-04 to end", "tree-cleanup"),
            ("a build slot for tree-04", "build-slot"),
            (
                "disk space: 20.0 GB free, under the 30.0 GB tests may need (half the tree ceiling) plus 0.0 GB that running builds may still write",
                "disk-space",
            ),
            (
                "the landing-2 lease, which another landing holds",
                "landing-tree",
            ),
            ("land-1 to release the idle job lock", "lock"),
            ("something new", "other"),
        ];
        for (what, expected) in cases {
            assert_eq!(cause(what, false), expected, "{what}");
        }
        assert_eq!(cause("anything", true), "cores");
    }

    #[test]
    fn a_mirrored_build_only_charges_time_the_host_spent_waiting() {
        let clock = Arc::new(FakeClock::new(Timestamp::from_millis(0)));
        let steps = Steps::new(clock.clone());
        let check = steps.begin(Kind::Verb("check".to_owned()), Work::default());
        let _entered = check.enter();
        let building = ["building client in tree-01".to_owned()];
        check.report(None, &building, None, None);
        clock.advance(30.0);
        let queue = super::waiting_with_progress(
            "the build of cli in tree-01 to finish before building client",
            None,
            Some(super::BuildWait::Outputs),
        );
        check.report(None, &building, None, None);
        clock.advance(20.0);
        drop(queue);
        clock.advance(60.0);
        check.report(None, &[], None, None);
        let by = &lock(&check.state).waited.by;
        assert_eq!(by.len(), 1);
        assert_eq!(by.get("build-outputs"), Some(&20.0));
    }
}
