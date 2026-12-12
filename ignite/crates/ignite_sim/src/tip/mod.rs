//! The simulator's `tip` part: tip rounds, the moves of `green` and `master`, culprit searches,
//! reverts and regression tickets. It follows "Tip verification", "Finding the culprit", "A
//! broken build is reverted" and "Regression tickets" in `docs/ignite.md`, and the daemon's
//! `ignite_daemon/src/tip/` (`verify.rs`, `split.rs`, `culprit.rs`, `revert.rs`), whose code
//! reads the hub and git and so cannot be called.
//!
//! Decisions it calls rather than copies: which checks run before `master` moves is
//! `ignite_core::tipround::select` (the daemon's own split), batches are
//! `ignite_core::tipround::cut`, and a check's verdict from its runs is `ignite_core::verdict`
//! (through [`Defects::verdict`]).
//!
//! [`Tip::step`] takes the defects and builds parts, since a round asks the one whether a check
//! fails and the other what a build costs. [`Part::handle`] alone has neither and does nothing,
//! so the main loop (`sim.rs`) must call `step` with them; the tests here drive it that way.
//!
//! Assumptions:
//!
//! - **Machines.** The tip machines are those with `tip_rounds` rows in the snapshot, each on its
//!   operating system as its platform. A machine runs checks of its platform, and the machines of
//!   the first tip machine's platform also run the portable checks, once for the fleet.
//!   A machine does not start a round on a commit another machine of its platform is verifying or
//!   has verified: the daemon's batch claims share one round's work between machines, which this
//!   model replaces by giving each tip to one machine of each platform.
//! - **Steps.** A round lists its families and builds their products at once, then runs the
//!   build checks, then the checks before `master` moves, then the checks after. Listing costs
//!   each family's median `listing` span in `tip_round_spans` as CPU seconds on one core (zero
//!   when none is recorded). A product is built incrementally from the commit the machine last
//!   built it at (`builds::cost`), in one tree per machine.
//! - **Which checks.** A round verifies the checks of the check book that are on, runnable on its
//!   platform, not deleted, not placed `off` or on a schedule by `[stage]`, and either have no
//!   cached result at the tip (`builds::cache`) or failed their last run, which is run again
//!   whatever the cache says (the daemon's rechecks). A family placed `tip` is an always family
//!   (before `master` moves whatever its score); one placed `post` is held until after.
//! - **The selection** reads the check book as it stood at the first event of the simulated UTC
//!   day, as the hub freezes its stats, with `[tip] billions` as the budget (seconds at the
//!   default `tip` rate, which `select` multiplies back). The areas are those of the landings
//!   since `master`. A check's newest result is when this part last ran it. No check is carried
//!   from a failed round, because a round here runs every check it selected before it reports.
//! - **Newest results at the start.** Before this part has run a check, its newest result is the
//!   end of the newest day with runs of it in `check_days` (any stage) up to the warm-up's start,
//!   and no later than that start. Without this, every check with a record would count as stale
//!   under `select`'s six-hour rule in the first rounds and run before `master` moves. The
//!   snapshot keeps runs by day only, so a check that ran early on its day looks up to a day
//!   newer than it is, and a few checks that the hub would find stale in the first six hours run
//!   after `master` moves instead. A check with no run in `check_days` keeps no result and is
//!   stale, as at the hub.
//! - **Costs.** A check costs its record's median in CPU seconds (billions over
//!   `BILLIONS_PER_CPU_SECOND`), times `checks.replace.<family>.cost` when set. There is no
//!   recorded tip command to ratio-adjust, so the model's cost is used directly. A batch asks for
//!   as many cores as it has checks, up to the machine's physical cores. The rerun of a failure
//!   costs nothing extra.
//! - **Verdicts.** A check fails when a defect at the tip has it as a detector, or by flake;
//!   [`Defects::verdict`] applies `ignite_core::verdict` to the runs. Only `Fail` holds `master`;
//!   a flaky verdict counts as a pass. Each verdict is added to the check book over the round's
//!   areas, as the hub records runs.
//! - **`green` and `master`** move to the newest commit every tip platform has passed: the build
//!   checks for `green`, and all checks before `master` moves for `master`. The pre-master
//!   instructions logged with a move are the checks of the round that passed at that commit.
//! - **The checks after `master` moves** run one family at a time; a newer `staging` tip stops
//!   the round before its next family.
//! - **Families on a schedule** (`{ every_hours = N }`) run every N hours from the first event,
//!   on the first tip machine of each platform, at the tip of the moment, as one `Run` command
//!   per family and platform. Their failures are handled as failures after `master` moves.
//! - **Culprit search** (see `culprit.rs`) runs on the machine that saw the failure; the hub's
//!   hand-off to a faster machine is not modelled. A round ends only once the searches for its
//!   build checks and its checks before `master` moves end. The searches for checks it runs
//!   after `master` moves, and for families on a schedule, run on after the round has ended.
//! - **A failed round moves `master` to an ancestor** of its tip when one qualifies (see
//!   `ancestor.rs`).
//! - **Reverts and regressions** (see `blame.rs`).
//! - **Not modelled:**
//!   - *Held rounds* (`[tip] held_minutes`). A round here already runs every check it selected
//!     before `master` moves whatever fails, which is what a held round does within the budget,
//!     so the difference is only that a held round then runs every check past the budget before
//!     it reports and files each failure's ticket as soon as its family ends. A failure past the
//!     budget is found here by the next round's checks after `master` moves instead, which needs
//!     `master` to move first; while it is held, such failures wait. This leaves the model's
//!     regression filing late during long stalls, not `master` lag, which the checks within the
//!     budget decide.
//!   - *The sweep after a single-culprit failure* and the run of every check past the budget
//!     when every failure has an open regression: their failures are found here one round later,
//!     by the checks after `master` moves.
//!   - *Coverage gaps, owed families and their sweeps across tips*: the checks after `master`
//!     moves start from the first family each round.

mod ancestor;
mod blame;
mod culprit;
mod plan;
mod round;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ignite_core::protocol::Class;
use ignite_core::time::Timestamp;

use crate::builds::Builds;
use crate::defects::Defects;
use crate::events::{CommandId, CommitId, Effects, Event, MachineId, Part};
use crate::rng::Rng;
use crate::scenario::{Scenario, StageRule};
use crate::snapshot::Snapshot;
use crate::state::{CheckBook, State};
use crate::time::{SimTime, Span};
use crate::world::{CommandSpec, Verb};

use blame::Stall;
use culprit::Search;
use plan::Catalog;
use round::Round;

/// Where the tip part's command IDs start, apart from every other part's.
const ID_BASE: u64 = 1 << 61;

const DAY_MS: u64 = 86_400_000;

/// The parts a round asks: whether a check fails, and what a build costs.
pub struct TipParts<'a> {
    pub defects: &'a mut Defects,
    pub builds: &'a mut Builds,
}

/// One machine that verifies tips.
#[derive(Debug)]
struct TipMachine {
    id: MachineId,
    platform: String,
    /// `fleet` or `cloud`, for build costs.
    kind: String,
    cores: u32,
    /// The commit each product was last built at in its tip tree.
    built: BTreeMap<String, CommitId>,
    round: Option<Round>,
    /// The commit of its last round.
    last: Option<CommitId>,
}

/// What a running command is for.
#[derive(Clone, Debug)]
enum Job {
    /// A step of the machine's round; the checks when it runs some.
    Round { machine: usize, checks: Vec<String> },
    /// A build of the machine's round, which leaves `product` built at the round's commit.
    Build { machine: usize, product: String },
    /// A run of a culprit search.
    Search(u32),
    /// A family on a schedule, run at `commit`.
    Scheduled {
        machine: usize,
        commit: CommitId,
        checks: Vec<String>,
    },
}

/// Where a failure was found, which decides how it is handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    /// A build check of a round.
    Build,
    /// A check before `master` moves.
    Before,
    /// A check after `master` moves, or of a family on a schedule.
    After,
}

/// What the part knows of one check's runs.
#[derive(Clone, Copy, Debug, Default)]
struct Ran {
    /// The newest commit it passed at.
    passed: Option<CommitId>,
    /// When it last ran.
    at: Option<SimTime>,
    /// Its last verdict was a failure.
    failing: bool,
}

/// The tip part.
#[derive(Debug)]
pub struct Tip {
    machines: Vec<TipMachine>,
    catalog: Catalog,
    rng: Rng,
    next_id: u64,
    jobs: BTreeMap<CommandId, Job>,
    searches: BTreeMap<u32, Search>,
    next_search: u32,
    /// The check book at the first event of the current UTC day, and that day.
    frozen: Option<(u64, CheckBook)>,
    ran: BTreeMap<String, Ran>,
    /// The newest commit each platform passed before `master` moves, and its build checks at.
    passed: BTreeMap<String, CommitId>,
    green: BTreeMap<String, CommitId>,
    reverted: BTreeSet<CommitId>,
    stalls: Vec<Stall>,
    /// When each family on a schedule runs next.
    schedule: BTreeMap<String, SimTime>,
    /// The checks each platform's rounds verify, by platform and whether it runs portable checks,
    /// with what they were derived from. They change only when a check is switched on or off or
    /// the scenario's deletions or stages change, and a snapshot can hold hundreds of thousands.
    verifiable: BTreeMap<(String, bool), Verifiable>,
}

/// One platform's verifiable checks and what they were derived from.
#[derive(Debug)]
struct Verifiable {
    book: u64,
    delete: Vec<String>,
    stage: BTreeMap<String, StageRule>,
    checks: Arc<Vec<String>>,
}

impl Tip {
    pub fn new(snapshot: &Snapshot, _scenario: &Scenario, seed: u64) -> Self {
        let tip_machines: BTreeSet<&str> = snapshot
            .tip_rounds
            .iter()
            .map(|r| r.machine.as_str())
            .collect();
        let machines = snapshot
            .machines
            .iter()
            .enumerate()
            .filter(|(_, m)| tip_machines.contains(m.name.as_str()))
            .map(|(i, m)| TipMachine {
                id: MachineId(u32::try_from(i).unwrap_or(u32::MAX)),
                platform: m.os.clone(),
                kind: m.kind.clone(),
                cores: m.physical_cores.max(1),
                built: BTreeMap::new(),
                round: None,
                last: None,
            })
            .collect();
        Tip {
            machines,
            catalog: Catalog::new(snapshot),
            rng: Rng::stream(seed, "tip"),
            next_id: ID_BASE,
            jobs: BTreeMap::new(),
            searches: BTreeMap::new(),
            next_search: 0,
            frozen: None,
            ran: seed_ran(snapshot),
            passed: BTreeMap::new(),
            green: BTreeMap::new(),
            reverted: BTreeSet::new(),
            stalls: Vec::new(),
            schedule: BTreeMap::new(),
            verifiable: BTreeMap::new(),
        }
    }

    /// The checks a round on `platform` verifies when nothing is cached
    /// ([`Catalog::verifiable`]), derived again only when what they depend on changed. The result
    /// cache is told the family of any it does not know, so that its pending checks cover them.
    fn verifiable(
        &mut self,
        state: &State,
        platform: &str,
        portable: bool,
        parts: &mut TipParts<'_>,
    ) -> Arc<Vec<String>> {
        let key = (platform.to_owned(), portable);
        let scenario = &state.scenario;
        if let Some(v) = self.verifiable.get(&key)
            && v.book == state.checks.version()
            && v.delete == scenario.checks.delete
            && v.stage == scenario.stage
        {
            return Arc::clone(&v.checks);
        }
        let checks = Arc::new(self.catalog.verifiable(state, platform, portable));
        for check in checks.iter() {
            if !parts.builds.cache.knows(check) {
                let family = self.catalog.family(state, check).to_owned();
                parts.builds.cache.add_check(check, &family);
            }
        }
        self.verifiable.insert(
            key,
            Verifiable {
                book: state.checks.version(),
                delete: scenario.checks.delete.clone(),
                stage: scenario.stage.clone(),
                checks: Arc::clone(&checks),
            },
        );
        checks
    }

    /// Handles one event, asking `parts` whether checks fail and what builds cost.
    pub fn step(
        &mut self,
        now: SimTime,
        ev: &Event,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        parts.builds.sync(&state.staging);
        let day = now.0 / DAY_MS;
        if self.frozen.as_ref().is_none_or(|(d, _)| *d != day) {
            self.frozen = Some((day, state.checks.clone()));
        }
        self.plan_schedules(now, state, fx);
        match ev {
            Event::StagingMoved(_) => self.start_idle(now, state, parts, fx),
            Event::CommandDone(id) => {
                if let Some(job) = self.jobs.remove(id) {
                    self.done(now, job, state, parts, fx);
                }
            }
            Event::TipRoundStep(_) => {
                self.run_schedules(now, state, fx);
                self.stalls_due(now, state, parts, fx);
            }
            _ => {}
        }
    }

    fn done(
        &mut self,
        now: SimTime,
        job: Job,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        match job {
            Job::Round { machine, checks } => {
                self.round_step_done(now, machine, &checks, state, parts, fx);
            }
            Job::Build { machine, product } => {
                let m = &mut self.machines[machine];
                if let Some(round) = &mut m.round {
                    m.built.insert(product, round.commit);
                    // The build is one of the commands the round's first step waits for.
                    round.pending = round.pending.saturating_sub(1);
                }
                self.advance(now, machine, state, parts, fx);
            }
            Job::Search(id) => self.search_run_done(now, id, state, parts, fx),
            Job::Scheduled {
                machine,
                commit,
                checks,
            } => {
                for check in &checks {
                    self.verdict(
                        now,
                        machine,
                        commit,
                        check,
                        Found::After,
                        &[],
                        state,
                        parts,
                        fx,
                    );
                }
            }
        }
    }

    /// Starts a round on each machine with none running, at the newest tip.
    fn start_idle(
        &mut self,
        now: SimTime,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        for machine in 0..self.machines.len() {
            self.maybe_start(now, machine, state, parts, fx);
        }
    }

    /// Starts a round on `machine` at the newest tip, unless it has one running, the tip is no
    /// newer than its last round's, or another machine of its platform has the tip.
    fn maybe_start(
        &mut self,
        now: SimTime,
        machine: usize,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let Some(tip) = state.tip() else {
            return;
        };
        let m = &self.machines[machine];
        if m.round.is_some() || m.last.is_some_and(|last| last >= tip) {
            return;
        }
        let taken = self.machines.iter().any(|other| {
            other.platform == m.platform
                && (other.round.as_ref().is_some_and(|r| r.commit >= tip)
                    || other.last.is_some_and(|last| last >= tip))
        });
        if taken {
            return;
        }
        self.start_round(now, machine, tip, state, parts, fx);
    }

    /// Asks the world to run a command of the part, and remembers what it is for.
    #[allow(clippy::too_many_arguments)]
    fn command(
        &mut self,
        machine: usize,
        verb: Verb,
        family: Option<String>,
        cpu_s: f64,
        parallel: f64,
        before_master: bool,
        state: &State,
        job: Job,
        fx: &mut Effects,
    ) -> CommandId {
        let id = CommandId(self.next_id);
        self.next_id += 1;
        let m = &self.machines[machine];
        let parallel = parallel.clamp(1.0, f64::from(m.cores));
        fx.start(CommandSpec {
            id,
            machine: m.id,
            class: Class::Tip,
            urgency: if before_master {
                state.tip_urgency()
            } else {
                None
            },
            verb,
            family,
            ticket: None,
            session: None,
            tree: None,
            cores_asked: parallel.ceil() as u32,
            cpu_s: cpu_s.max(0.0),
            max_parallel: parallel,
            shrinks: verb == Verb::Build,
            on_tip_reserve: before_master,
            resources: Vec::new(),
        });
        self.jobs.insert(id, job);
        id
    }

    /// Adds the families newly on a schedule and asks to be woken when each is due.
    fn plan_schedules(&mut self, now: SimTime, state: &State, fx: &mut Effects) {
        let Some(first) = self.machines.first().map(|m| m.id) else {
            return;
        };
        for (family, rule) in &state.scenario.stage {
            let StageRule::Every { every_hours } = rule else {
                continue;
            };
            if self.schedule.contains_key(family) || every_hours.is_nan() || *every_hours <= 0.0 {
                continue;
            }
            let due = now + Span::from_secs_f64(every_hours * 3600.0);
            self.schedule.insert(family.clone(), due);
            fx.schedule(due, Event::TipRoundStep(first));
        }
    }

    /// Runs each family on a schedule that is due, at the tip, and plans its next run.
    fn run_schedules(&mut self, now: SimTime, state: &State, fx: &mut Effects) {
        let Some(first) = self.machines.first().map(|m| m.id) else {
            return;
        };
        let Some(tip) = state.tip() else {
            return;
        };
        let due: Vec<String> = self
            .schedule
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(family, _)| family.clone())
            .collect();
        for family in due {
            let Some(StageRule::Every { every_hours }) = state.scenario.stage.get(&family) else {
                self.schedule.remove(&family);
                continue;
            };
            let next = now + Span::from_secs_f64(every_hours * 3600.0);
            self.schedule.insert(family.clone(), next);
            fx.schedule(next, Event::TipRoundStep(first));
            let mut platforms_done: BTreeSet<String> = BTreeSet::new();
            for machine in 0..self.machines.len() {
                let platform = self.machines[machine].platform.clone();
                if !platforms_done.insert(platform.clone()) {
                    continue;
                }
                let portable = platforms_done.len() == 1;
                let checks: Vec<String> = plan::family_checks(state, &family)
                    .filter(|check| self.catalog.runs_on(check, &platform, portable))
                    .collect();
                if checks.is_empty() {
                    continue;
                }
                let cpu_s = checks.iter().map(|c| plan::cost(state, c)).sum();
                let parallel = checks.len() as f64;
                self.command(
                    machine,
                    Verb::Run,
                    Some(family.clone()),
                    cpu_s,
                    parallel,
                    false,
                    state,
                    Job::Scheduled {
                        machine,
                        commit: tip,
                        checks,
                    },
                    fx,
                );
            }
        }
    }
}

/// Each check's last run before the warm-up, from the snapshot's `check_days`, as the module
/// header says.
fn seed_ran(snapshot: &Snapshot) -> BTreeMap<String, Ran> {
    let start = snapshot.meta.warmup_from;
    let start_day = start.day();
    let mut newest: BTreeMap<&str, &str> = BTreeMap::new();
    for row in &snapshot.check_days {
        if row.runs == 0 || row.day.as_str() > start_day.as_str() {
            continue;
        }
        let day = newest.entry(row.check_name.as_str()).or_default();
        *day = (*day).max(row.day.as_str());
    }
    newest
        .into_iter()
        .filter_map(|(check, day)| {
            let midnight = Timestamp::parse(&format!("{day}T00:00:00Z")).ok()?;
            let end = midnight.plus_seconds(86_400.0).min(start);
            let ran = Ran {
                at: Some(SimTime::from_timestamp(end)),
                ..Ran::default()
            };
            Some((check.to_owned(), ran))
        })
        .collect()
}

impl Part for Tip {
    /// Does nothing: the main loop calls [`Tip::step`], which needs the defects and builds parts.
    fn handle(&mut self, _now: SimTime, _ev: &Event, _state: &mut State, _fx: &mut Effects) {}
}
