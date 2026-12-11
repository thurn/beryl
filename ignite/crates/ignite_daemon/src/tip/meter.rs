//! Where a tip verification round's time went (see "How long a round takes" in
//! `docs/ignite.md`).
//!
//! A round runs with a [`Context`] whose launcher and builds are wrapped, so every command and
//! every build the round starts, through whichever part of the daemon, is counted:
//!
//! - a command that is given a results file (`IGNITE_RESULTS`) or nextest's JSON output runs
//!   checks, and any other command the round launches lists a family;
//! - the time a command waited for cores is its `queued_s`, apart from the time it ran;
//! - a build counts the time the host was awake from when it was asked for until it is current,
//!   so a build joined while another command runs it counts too;
//! - host sleep is the difference between elapsed and awake time, measured once per round;
//! - listing alone is the wall time during which some `list` command was running and no check
//!   command and no build was. Only that part counts towards a slow round, because a listing
//!   that runs beside a build or another family's checks delays nothing. A `list` command
//!   counts from when it is launched, so a stretch it spends waiting for cores while nothing
//!   else of the round runs counts as listing alone too.
//!
//! - each family's phases are noted as intervals from the round's start ([`FamilySpan`]): a
//!   command's wait for cores, then its listing or its checks, by the family `FAMILY_ENV`
//!   names, and a build by the family [`BuildFor::family`] names, or by its product when no
//!   one family asked for it. Checks that ran after `master` moved count as
//!   [`SpanPhase::ChecksAfter`].
//!
//! When the round ends it sends one [`TipRound`] to the hub, which files an improvement ticket
//! when too much of the round went to listing and to Ignite's own work between commands. Time
//! spent waiting for cores is counted and shown but files nothing (see
//! [`TipRound::overhead`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use ignite_core::family_budget::{FamilyBudget, Place, Spent};
use ignite_core::ids::{Commit, TreeId};
use ignite_core::protocol::Usage;
use ignite_core::time::Timestamp;
use ignite_core::tipround::{FamilySpan, SpanPhase, TipRound, merge_spans};
use ignite_core::traits::{BuildFor, BuildResult, Builds, Clock, CommandSpec, Launcher, RunResult};

use crate::checks::adapters::{FAMILY_ENV, NEXTEST_JSON_ENV, RESULTS_ENV};
use crate::server::Context;

/// What a round counted while it ran, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(clippy::struct_field_names)]
struct Parts {
    checks_s: f64,
    listing_s: f64,
    building_s: f64,
    waiting_s: f64,
}

/// How many checks a round ran and how many the cache answered, and how it split its checks by
/// the tip budget.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Tally {
    pub ran: u32,
    pub cached: u32,
    pub budget: Option<ignite_core::tipround::RoundBudget>,
    pub decisions: Vec<ignite_core::tipround::CheckDecision>,
    /// When `master` moved to the tip, if it did.
    pub master_at: Option<Timestamp>,
    /// For each family, how many checks the round left to other machines without building
    /// the family (see `families`). Recorded in the round's budget, when it has one.
    pub elsewhere: std::collections::BTreeMap<String, u32>,
    /// For each family, how many checks the round dropped because their platform's results are
    /// deferred. Recorded in the round's budget, when it has one.
    pub deferred: std::collections::BTreeMap<String, u32>,
    /// For each family in `deferred`, the platforms whose checks were dropped.
    pub deferred_on:
        std::collections::BTreeMap<String, std::collections::BTreeSet<ignite_core::config::Os>>,
}

/// Which of the round's commands and builds are running, for timing listing alone.
#[derive(Clone, Copy, Debug)]
struct Running {
    listing: u32,
    /// Check commands and builds.
    other: u32,
    /// When either count last changed.
    since: Timestamp,
    /// Seconds during which `listing` was above zero and `other` was zero.
    listing_alone_s: f64,
}

/// What started or ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Activity {
    Listing,
    Other,
}

/// Clocks that measure the awake portion and the elapsed duration of a round.
#[derive(Clone)]
pub(super) struct Clocks {
    awake: Arc<dyn Clock>,
    continuous: Arc<dyn Clock>,
}

impl Clocks {
    pub(super) fn native() -> Self {
        Self {
            awake: Arc::new(ignite_os::system::AwakeClock),
            continuous: Arc::new(ignite_os::system::ContinuousClock),
        }
    }
}

struct RoundTime {
    clocks: Clocks,
    awake_start: Timestamp,
    continuous_start: Timestamp,
}

impl RoundTime {
    fn start(clocks: Clocks) -> Self {
        // Bracket the elapsed interval with awake readings so a scheduling delay
        // between the clock reads cannot be mistaken for sleep.
        Self {
            awake_start: clocks.awake.now(),
            continuous_start: clocks.continuous.now(),
            clocks,
        }
    }

    fn elapsed(&self) -> (f64, f64) {
        let elapsed = self
            .clocks
            .continuous
            .now()
            .seconds_since(self.continuous_start)
            .max(0.0);
        let awake = self
            .clocks
            .awake
            .now()
            .seconds_since(self.awake_start)
            .max(0.0);
        // Ignore small differences between readings of the two clocks on an awake host.
        let sleep = (elapsed - awake).max(0.0);
        (elapsed, if sleep >= 0.5 { sleep } else { 0.0 })
    }
}

/// Counts one round's time. See the module documentation.
pub(super) struct Meter {
    start: Timestamp,
    time: RoundTime,
    parts: Mutex<Parts>,
    running: Mutex<Running>,
    /// What each family's check commands spent, by the family `FAMILY_ENV` names, for the
    /// family budgets.
    spent: Mutex<BTreeMap<String, Spent>>,
    /// Each family's phases so far, unmerged. Every check command counts as
    /// [`SpanPhase::ChecksBefore`] until [`Meter::finish`] knows when `master` moved.
    spans: Mutex<Vec<FamilySpan>>,
}

impl Meter {
    /// Starts counting now, and returns the meter with the context the round runs with.
    pub(super) fn start(ctx: &Context, clocks: Option<Clocks>) -> (Arc<Meter>, Context) {
        let start = ctx.clock.now();
        let time = RoundTime::start(clocks.unwrap_or_else(|| Clocks {
            awake: ctx.clock.clone(),
            continuous: ctx.clock.clone(),
        }));
        let awake_start = time.awake_start;
        let meter = Arc::new(Meter {
            start,
            time,
            parts: Mutex::new(Parts::default()),
            running: Mutex::new(Running {
                listing: 0,
                other: 0,
                since: awake_start,
                listing_alone_s: 0.0,
            }),
            spent: Mutex::new(BTreeMap::new()),
            spans: Mutex::new(Vec::new()),
        });
        let mut metered = ctx.clone();
        metered.launcher = Arc::new(MeteredLauncher {
            inner: ctx.launcher.clone(),
            meter: meter.clone(),
        });
        metered.builds = Arc::new(MeteredBuilds {
            inner: ctx.builds.clone(),
            meter: meter.clone(),
        });
        (meter, metered)
    }

    fn add(&self, change: impl FnOnce(&mut Parts)) {
        change(&mut self.parts.lock().unwrap_or_else(PoisonError::into_inner));
    }

    /// Records that `activity` started (`+1`) or ended (`-1`) now, first adding the stretch
    /// since the last change to listing alone when only listing was running through it.
    fn shift(&self, activity: Activity, step: i32) {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.time.clocks.awake.now();
        if running.listing > 0 && running.other == 0 {
            running.listing_alone_s += now.seconds_since(running.since).max(0.0);
        }
        let count = match activity {
            Activity::Listing => &mut running.listing,
            Activity::Other => &mut running.other,
        };
        *count = count.saturating_add_signed(step);
        running.since = now;
    }

    /// Runs `work` as one `activity`, counted as running from start to end.
    fn during<T>(&self, activity: Activity, work: impl FnOnce() -> T) -> T {
        self.shift(activity, 1);
        let result = work();
        self.shift(activity, -1);
        result
    }

    /// Seconds since the round started, on the clock that counts host sleep, as `wall_s` does.
    fn offset(&self) -> f64 {
        self.time
            .clocks
            .continuous
            .now()
            .seconds_since(self.time.continuous_start)
            .max(0.0)
    }

    fn span(&self, family: &str, phase: SpanPhase, start_s: f64, end_s: f64) {
        self.spans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(FamilySpan {
                family: family.to_owned(),
                phase,
                start_s,
                end_s,
            });
    }

    /// Counts `seconds` the round waited for a landing tree as waiting for a resource, like the
    /// wait for cores, so it is not left in the round's "other" time.
    pub(super) fn waited_for_tree(&self, seconds: f64) {
        self.add(|parts| parts.waiting_s += seconds.max(0.0));
    }

    /// Counts one command that was launched `start_s` and ended `end_s` seconds into the round.
    fn command(&self, spec: &CommandSpec, usage: &Usage, start_s: f64, end_s: f64) {
        let runs_checks = runs_checks(spec);
        let family = spec.env.iter().find(|(key, _)| key == FAMILY_ENV);
        if let Some((_, family)) = family {
            // The supervisor counts the wait for cores from the launch, before the command ran.
            let started = start_s + usage.queued_s.clamp(0.0, (end_s - start_s).max(0.0));
            if started > start_s {
                self.span(family, SpanPhase::Waiting, start_s, started);
            }
            let phase = if runs_checks {
                SpanPhase::ChecksBefore
            } else {
                SpanPhase::Listing
            };
            self.span(family, phase, started, end_s);
        }
        if let (true, Some((_, family))) = (runs_checks, family) {
            let mut spent = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
            spent.entry(family.clone()).or_default().add(usage);
        }
        self.add(|parts| {
            parts.waiting_s += usage.queued_s.max(0.0);
            if runs_checks {
                parts.checks_s += usage.wall_s.max(0.0);
            } else {
                parts.listing_s += usage.wall_s.max(0.0);
            }
        });
    }

    /// The round's record, ended now, naming in its budget the families whose check commands
    /// ran past the `tip_seconds` of their budget in `budgets`.
    pub(super) fn finish(
        &self,
        ctx: &Context,
        tip: &Commit,
        tally: &Tally,
        budgets: &BTreeMap<String, FamilyBudget>,
    ) -> TipRound {
        // Closes the stretch since the last change, so a listing still running counts.
        self.shift(Activity::Listing, 0);
        let now = ctx.clock.now();
        let (wall_s, sleep_s) = self.time.elapsed();
        let parts = *self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        let master_s = tally
            .master_at
            .map(|moved| moved.seconds_since(self.start).max(0.0));
        let spans = std::mem::take(&mut *self.spans.lock().unwrap_or_else(PoisonError::into_inner));
        let listing_alone_s = self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .listing_alone_s;
        TipRound {
            commit: tip.clone(),
            machine: ctx.machine.clone(),
            at: now,
            wall_s,
            sleep_s: Some(sleep_s),
            ran: tally.ran,
            cached: tally.cached,
            checks_s: parts.checks_s,
            listing_s: parts.listing_s,
            listing_alone_s: Some(listing_alone_s),
            building_s: parts.building_s,
            waiting_s: parts.waiting_s,
            decisions: tally.decisions.clone(),
            spans: merge_spans(after_master(spans, master_s)),
            budget: tally.budget.clone().map(|mut budget| {
                budget.master_s = master_s;
                budget.elsewhere.clone_from(&tally.elsewhere);
                budget.deferred.clone_from(&tally.deferred);
                budget.deferred_on.clone_from(&tally.deferred_on);
                budget.over_budget = ignite_core::family_budget::overruns(
                    budgets.iter().map(|(name, budget)| (name.as_str(), budget)),
                    &self.spent.lock().unwrap_or_else(PoisonError::into_inner),
                    Place::Tip,
                );
                budget
            }),
        }
    }
}

/// `spans` with the part of each check span from `master_s` on counted as
/// [`SpanPhase::ChecksAfter`], so that the end of the last [`SpanPhase::ChecksBefore`] span is
/// when `master` moved. Unchanged when `master` did not move.
fn after_master(spans: Vec<FamilySpan>, master_s: Option<f64>) -> Vec<FamilySpan> {
    let Some(master_s) = master_s else {
        return spans;
    };
    let mut split = Vec::with_capacity(spans.len());
    for span in spans {
        if span.phase != SpanPhase::ChecksBefore || span.end_s <= master_s {
            split.push(span);
        } else if span.start_s >= master_s {
            split.push(FamilySpan {
                phase: SpanPhase::ChecksAfter,
                ..span
            });
        } else {
            split.push(FamilySpan {
                end_s: master_s,
                ..span.clone()
            });
            split.push(FamilySpan {
                phase: SpanPhase::ChecksAfter,
                start_s: master_s,
                ..span
            });
        }
    }
    split
}

/// Sends a round's record. The hub may file an improvement ticket for it; a hub that refuses
/// the record is logged and never changes the round's outcome.
pub(super) fn send(ctx: &Context, round: &TipRound) {
    eprintln!("ignite: tip {} round: {}", round.commit, round.summary());
    match ctx.hub.tip_round(round) {
        Ok(filed) => {
            if let (Some(ticket), true) = (filed.ticket, filed.created) {
                eprintln!("ignite: the slow round filed improvement ticket {ticket}");
            }
        }
        Err(error) => eprintln!("ignite: tip round record not sent: {error}"),
    }
}

/// Whether `spec` runs checks; any other command a round launches lists a family.
fn runs_checks(spec: &CommandSpec) -> bool {
    spec.env
        .iter()
        .any(|(key, _)| key == RESULTS_ENV || key == NEXTEST_JSON_ENV.0)
}

fn activity_of(spec: &CommandSpec) -> Activity {
    if runs_checks(spec) {
        Activity::Other
    } else {
        Activity::Listing
    }
}

/// The round's launcher: the daemon's, counting each command.
struct MeteredLauncher {
    inner: Arc<dyn Launcher>,
    meter: Arc<Meter>,
}

impl Launcher for MeteredLauncher {
    fn run(&self, spec: &CommandSpec) -> RunResult {
        self.counted(spec, || self.inner.run(spec))
    }

    fn run_until(&self, spec: &CommandSpec, cancelled: &(dyn Fn() -> bool + Sync)) -> RunResult {
        self.counted(spec, || self.inner.run_until(spec, cancelled))
    }
}

impl MeteredLauncher {
    fn counted(&self, spec: &CommandSpec, run: impl FnOnce() -> RunResult) -> RunResult {
        let start_s = self.meter.offset();
        let result = self.meter.during(activity_of(spec), run);
        self.meter
            .command(spec, &result.usage, start_s, self.meter.offset());
        result
    }
}

/// The round's builds: the daemon's, counting the time until each product is current.
struct MeteredBuilds {
    inner: Arc<dyn Builds>,
    meter: Arc<Meter>,
}

impl MeteredBuilds {
    /// Runs `build`, charging its time to the round and to `row`: the family that asked for
    /// it, or its product.
    fn timed(&self, row: &str, build: impl FnOnce() -> BuildResult) -> BuildResult {
        let clock = &self.meter.time.clocks.awake;
        let start = clock.now();
        let start_s = self.meter.offset();
        let result = self.meter.during(Activity::Other, build);
        let seconds = clock.now().seconds_since(start).max(0.0);
        self.meter.add(|parts| parts.building_s += seconds);
        self.meter
            .span(row, SpanPhase::Building, start_s, self.meter.offset());
        result
    }
}

impl Builds for MeteredBuilds {
    fn ensure(&self, tree: &TreeId, product: &str, packages: &[String]) -> BuildResult {
        self.timed(product, || self.inner.ensure(tree, product, packages))
    }

    fn ensure_for(
        &self,
        tree: &TreeId,
        product: &str,
        packages: &[String],
        who: &BuildFor,
    ) -> BuildResult {
        let row = who.family.as_deref().unwrap_or(product);
        self.timed(row, || self.inner.ensure_for(tree, product, packages, who))
    }

    // Nextest must use the same package selection as the build it waits for.
    fn selected(&self, tree: &TreeId, product: &str, packages: &[String]) -> Vec<String> {
        self.inner.selected(tree, product, packages)
    }

    fn has_built(&self, tree: &TreeId, product: &str) -> bool {
        self.inner.has_built(tree, product)
    }

    fn forget(&self, tree: &TreeId) {
        self.inner.forget(tree);
    }

    fn held_in(&self, tree: &TreeId, dirs: &[String]) -> std::collections::BTreeSet<String> {
        self.inner.held_in(tree, dirs)
    }

    fn copy_held(&self, from: &TreeId, to: &TreeId, dirs: &[String]) {
        self.inner.copy_held(from, to, dirs);
    }
}

#[cfg(test)]
mod tests {
    use ignite_core::fakes::{FakeBuilds, FakeClock};

    use super::*;

    fn meter(clock: &Arc<FakeClock>) -> Meter {
        let start = clock.now();
        Meter {
            start,
            time: RoundTime::start(Clocks {
                awake: clock.clone(),
                continuous: clock.clone(),
            }),
            parts: Mutex::new(Parts::default()),
            running: Mutex::new(Running {
                listing: 0,
                other: 0,
                since: start,
                listing_alone_s: 0.0,
            }),
            spent: Mutex::new(BTreeMap::new()),
            spans: Mutex::new(Vec::new()),
        }
    }

    /// A command of `family` that lists it, or runs its checks when `checks` is set.
    fn spec(family: &str, checks: bool) -> CommandSpec {
        let mut env = vec![(FAMILY_ENV.to_owned(), family.to_owned())];
        if checks {
            env.push((RESULTS_ENV.to_owned(), "results.jsonl".to_owned()));
        }
        CommandSpec {
            args: vec!["runner".to_owned()],
            cwd: std::path::PathBuf::from("/repo"),
            env,
            class: ignite_core::protocol::Class::Tip,
            cores: 1,
            resources: Vec::new(),
            grows: false,
            tree: None,
            ticket: None,
            hang_limit_s: None,
            reserve: None,
        }
    }

    fn context(clock: &Arc<FakeClock>) -> Context {
        Context {
            config: ignite_core::config::Config::parse(
                "ignite.toml",
                r#"
                [repository]
                remote = "origin"
                staging = "staging"
                master = "master"
                trees = "trees"
                checks = "checks"
                [hub]
                url = "http://localhost:1"
                project = "test"
                [gate]
                threshold = 0.004
                seconds = 60
                "#,
            )
            .unwrap(),
            repo: std::path::PathBuf::from("/repo"),
            machine: ignite_core::ids::MachineId::new("m-1").unwrap(),
            clock: clock.clone(),
            hub: Arc::new(ignite_core::fakes::FakeHub::default()),
            git: Arc::new(ignite_core::fakes::FakeGit::default()),
            launcher: Arc::new(ignite_core::fakes::FakeLauncher::default()),
            builds: Arc::new(FakeBuilds::default()),
            session: None,
            tree: None,
        }
    }

    /// Commands and builds that each take `seconds` on the fake clock, a command after
    /// waiting `queued_s` of it for cores.
    struct Takes {
        clock: Arc<FakeClock>,
        seconds: Mutex<f64>,
        queued_s: Mutex<f64>,
    }

    impl Takes {
        fn next(&self, seconds: f64, queued_s: f64) {
            *self.seconds.lock().unwrap() = seconds;
            *self.queued_s.lock().unwrap() = queued_s;
        }
    }

    impl Launcher for Takes {
        fn run(&self, _spec: &CommandSpec) -> RunResult {
            let wall_s = *self.seconds.lock().unwrap();
            self.clock.advance(wall_s);
            RunResult {
                exit: Some(0),
                output: std::path::PathBuf::from("/out"),
                usage: Usage {
                    wall_s,
                    queued_s: *self.queued_s.lock().unwrap(),
                    ..Usage::default()
                },
                hung: false,
            }
        }
    }

    impl Builds for Takes {
        fn ensure(&self, _tree: &TreeId, _product: &str, _packages: &[String]) -> BuildResult {
            self.clock.advance(*self.seconds.lock().unwrap());
            BuildResult::Current
        }
    }

    /// A family's build, then its checks after a wait for cores, then its checks past the
    /// budget once `master` moved, each at the offsets they ran; a build no one family asked
    /// for is charged to its product.
    #[test]
    fn a_round_records_each_familys_phases_at_their_offsets() {
        let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
        let meter = Arc::new(meter(&clock));
        let takes = Arc::new(Takes {
            clock: clock.clone(),
            seconds: Mutex::new(0.0),
            queued_s: Mutex::new(0.0),
        });
        let builds = MeteredBuilds {
            inner: takes.clone(),
            meter: meter.clone(),
        };
        let launcher = MeteredLauncher {
            inner: takes.clone(),
            meter: meter.clone(),
        };
        let tree = TreeId::new("landing-1").unwrap();
        let who = |family: Option<&str>| BuildFor {
            class: ignite_core::protocol::Class::Tip,
            ticket: None,
            session: None,
            retry_failure: false,
            reserve: None,
            family: family.map(str::to_owned),
        };

        takes.next(20.0, 0.0);
        builds.ensure_for(&tree, "tests", &[], &who(Some("unit")));
        takes.next(35.0, 5.0);
        launcher.run(&spec("unit", true));
        let master_at = clock.now();
        takes.next(10.0, 0.0);
        launcher.run(&spec("unit", true));
        takes.next(3.0, 0.0);
        builds.ensure_for(&tree, "tools", &[], &who(None));
        let tally = Tally {
            master_at: Some(master_at),
            ..Tally::default()
        };
        let round = meter.finish(
            &context(&clock),
            &Commit::new("abc1234").unwrap(),
            &tally,
            &BTreeMap::new(),
        );

        let spans: Vec<_> = round
            .spans
            .iter()
            .map(|span| (span.family.as_str(), span.phase, span.start_s, span.end_s))
            .collect();
        assert_eq!(
            spans,
            [
                ("tools", SpanPhase::Building, 65.0, 68.0),
                ("unit", SpanPhase::Building, 0.0, 20.0),
                ("unit", SpanPhase::Waiting, 20.0, 25.0),
                ("unit", SpanPhase::ChecksBefore, 25.0, 55.0),
                ("unit", SpanPhase::ChecksAfter, 55.0, 65.0),
            ]
        );
    }

    /// A round whose `slow` family's check commands ran 700 s against a `tip_seconds` of 600
    /// names that family in its budget, and not the `quick` family within its own; the
    /// family's listing does not count towards what it spent.
    #[test]
    fn a_family_past_its_tip_seconds_is_named_in_the_round_budget() {
        let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
        let meter = meter(&clock);
        let command = |family: &str, checks: bool, wall_s: f64| {
            let usage = Usage {
                wall_s,
                ..Usage::default()
            };
            meter.command(&spec(family, checks), &usage, 0.0, wall_s);
        };
        command("slow", true, 400.0);
        command("slow", true, 300.0);
        command("quick", true, 30.0);
        command("quick", false, 900.0);
        let ctx = context(&clock);
        let tally = Tally {
            budget: Some(ignite_core::tipround::RoundBudget::default()),
            ..Tally::default()
        };
        let budget = |tip_seconds| FamilyBudget {
            tip_seconds: Some(tip_seconds),
            ..FamilyBudget::default()
        };
        let budgets = BTreeMap::from([
            ("slow".to_owned(), budget(600)),
            ("quick".to_owned(), budget(60)),
        ]);

        let round = meter.finish(&ctx, &Commit::new("abc1234").unwrap(), &tally, &budgets);

        let over = round.budget.unwrap().over_budget;
        assert_eq!(over.len(), 1, "{over:?}");
        assert_eq!(over[0].text(), "slow 700 s (budget 600 s)");
    }

    #[test]
    fn tip_nextest_uses_the_builds_package_selection() {
        let tree = TreeId::new("landing-1").unwrap();
        let inner = Arc::new(FakeBuilds::default());
        // The subset's features differ, so the build manager builds the whole workspace.
        inner.script_selected(&tree, "tests", &[]);
        let builds = MeteredBuilds {
            inner,
            meter: Arc::new(meter(&Arc::new(FakeClock::new(Timestamp::EPOCH)))),
        };
        let requested = ["core".to_owned()];

        assert!(builds.selected(&tree, "tests", &requested).is_empty());
    }

    #[test]
    fn a_round_counts_sleep_once_and_only_charges_awake_time_to_builds() {
        let awake = Arc::new(FakeClock::new(Timestamp::from_millis(55_000)));
        let continuous = Arc::new(FakeClock::new(Timestamp::from_millis(95_000)));
        let mut meter = meter(&awake);
        meter.time = RoundTime::start(Clocks {
            awake: awake.clone(),
            continuous: continuous.clone(),
        });
        let builds = MeteredBuilds {
            inner: Arc::new(FakeBuilds::default()),
            meter: Arc::new(meter),
        };
        let tree = TreeId::new("landing-1").unwrap();
        builds.timed("tests", || {
            continuous.advance(910.0);
            awake.advance(10.0);
            builds.inner.ensure(&tree, "tests", &[])
        });
        assert_eq!(builds.meter.time.elapsed(), (910.0, 900.0));
        assert!((builds.meter.parts.lock().unwrap().building_s - 10.0).abs() < 1e-9);
    }

    fn alone(meter: &Meter) -> f64 {
        meter.shift(Activity::Listing, 0);
        meter.running.lock().unwrap().listing_alone_s
    }

    /// A family's `list` that runs beside another family's build delays nothing, so only the
    /// stretches with listing and nothing else count.
    #[test]
    fn listing_counts_alone_only_while_nothing_else_runs() {
        let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
        let meter = meter(&clock);
        // 0-10 s: one listing alone. 10-70 s: a build starts beside it. 70-80 s: the listing
        // ends at 70 and a second one runs beside the build until 80. 80-100 s: the build ends,
        // the second listing runs alone. 100-130 s: nothing runs.
        meter.shift(Activity::Listing, 1);
        clock.advance(10.0);
        meter.shift(Activity::Other, 1);
        clock.advance(60.0);
        meter.shift(Activity::Listing, -1);
        meter.shift(Activity::Listing, 1);
        clock.advance(10.0);
        meter.shift(Activity::Other, -1);
        clock.advance(20.0);
        meter.shift(Activity::Listing, -1);
        clock.advance(30.0);
        assert!((alone(&meter) - 30.0).abs() < 1e-9);
        // Two listings at once count once.
        meter.shift(Activity::Listing, 1);
        meter.shift(Activity::Listing, 1);
        clock.advance(5.0);
        assert!((alone(&meter) - 35.0).abs() < 1e-9);
    }

    /// A round that queued for a landing tree counts that time with the wait for cores, so
    /// the time is not left over as Ignite's own work between commands.
    #[test]
    fn waiting_for_a_tree_is_counted_as_waiting_not_as_other_time() {
        let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
        let meter = meter(&clock);
        clock.advance(600.0);
        meter.waited_for_tree(400.0);
        let round = meter.finish(
            &context(&clock),
            &Commit::new("abc1234").unwrap(),
            &Tally::default(),
            &BTreeMap::new(),
        );
        assert!((round.waiting_s - 400.0).abs() < 1e-9);
        assert!((round.other_s() - 200.0).abs() < 1e-9);
    }
}
