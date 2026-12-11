//! The simulator's `gate` part: landing gates (the checks chosen by score for a change) and
//! landing onto `staging`. It models `ignite land` as `docs/ignite.md` describes it in "Where
//! regression checks run", "The gate", "Landing by verdict", "Strict mode" and "Express
//! landings", and follows the daemon's gate (`ignite_daemon`'s landing code) only where those
//! sections say.
//!
//! The agents part drives it: it calls [`Gate::gate`] with a [`GateRequest`] when a worker
//! lands, waits for the [`Event::AgentWake`] the gate schedules when it ends, reads
//! [`Gate::outcome`], and calls [`Gate::land`]. Any rechecks of a landing end the same way, and
//! the commit it pushes is in [`Gate::landed`].
//!
//! - [`select`]: which checks run (`ignite_core::gate::plan`, with `stage.<family>` rules).
//! - [`costs`]: what the gate's commands cost.
//! - `land.rs`: the verdict, strict and express landings.
//!
//! Assumptions (each file lists its own):
//!
//! - **A gate is phases of commands.** First the listing of each family that has checks in the
//!   plan, and the builds its checks need, all at once; when they are done, one check batch per
//!   family that runs, all at once. All are class `land` commands on the request's machine. A
//!   family's listing and a product's build start at the same time because the daemon lists the
//!   families that need no build while building (`docs/ignite.md`, "The gate"), and the
//!   simulator does not tell which families need one.
//! - **Costs.** A check batch costs the planned checks' summed billions of instructions at
//!   `BILLIONS_PER_CPU_SECOND`, the instruction model every gate cost uses. A build costs what
//!   the builds part says for the request's tree, times the largest `checks.replace.<family>.
//!   build_cost` share among the families that need the product; a product the tree already
//!   built at the tip costs its incremental rebuild and the gate marks the tree built when it
//!   starts.
//! - **Recorded gates are ratio-adjusted.** When the request carries the recorded gate's check
//!   commands ([`GateRequest::recorded`]), each family that both the recorded gate and this one
//!   run takes its recorded CPU seconds less its listing (the family's start-up, charged as its
//!   own command), times the ratio of the family's planned billions under the scenario to its
//!   planned billions under history's model (`select::Model::History`: the check book's costs as
//!   recorded and the baseline scenario's `land.gate_seconds` and `land.gate_threshold`), by
//!   `costs::adjust`. Under the baseline the ratio is 1, so a gate costs what history recorded. A
//!   family history did not run here, or a gate with no history (a synthetic ticket, an inserted
//!   fix loop's gate), is costed by the model. Builds are always modelled: the snapshot does not
//!   say what state the recorded gate's tree was in, so no history model of its builds exists.
//! - **Failures are decided when the gate starts** from the defects present then, and take
//!   effect when its commands end, which is when [`Event::AgentWake`] fires. A check fails when a
//!   defect that a worker's tree holds (the ticket's own defects, or one already on `staging` at
//!   its base) lists it as a detector and not every such defect was already on the base commit
//!   (which would make it a failure of `staging`, attributed to it, not to the change), or by
//!   flake at its recorded rate. A flake's rerun follows `ignite_core::verdict` and costs
//!   nothing extra.
//! - **Family order.** Families are taken in order of planned billions per expected failure,
//!   cheapest first, as the daemon starts them (`docs/ignite.md`, "The gate"). Families answered
//!   wholly from the cache come first there; here they run no command, so they have no place in
//!   the order. `report = first` stops after the first family with a failure in that order, and
//!   starts neither the later families' batches nor their runs: their checks are neither run nor
//!   recorded. `all` and `stream` run every family.
//! - **Failure times.** Each failed family's time is the end of its own check batch (or the
//!   gate's end, for a family whose batch cost nothing), kept in [`GateOutcome::failed_at`] and
//!   readable while the gate runs through [`Gate::running`]. With `stream` the agents part
//!   reports each failure at that time; with `first` and `all`, at the gate's end. A worker that
//!   fixed the streamed failures may ask for a new gate before the old one ends; the new gate
//!   replaces the old, whose commands run to their end (their CPU is spent) but decide nothing.
//! - **Detections are stamped when the gate starts**, since failures are decided then.
//! - **The check book** gets one run per check that ran, and a failure if it failed, in each of
//!   the change's areas, when the gate starts.
//! - **The result cache** learns that a passed check ran at the landed commit one call after the
//!   landing (the next `gate` or `land`), because the cache belongs to the builds part and the
//!   `handle` of this part cannot reach it.
//! - **Express landings** run one command of the recorded express cost, never fail, and run no
//!   check. The agents part marks a change as express, since which files make one is the
//!   repository's configuration. A mistake they hide is caught by tip verification, as the
//!   documentation says.
//! - **Tickets** are not marked landed here: the agents part releases the ticket.
//! - **`{ every_hours = N }` families** run on the tip's moment, which belongs to the tip part;
//!   the gate holds them like `"tip"`.

pub mod costs;
mod land;
mod select;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::budget::Budget;
use ignite_core::protocol::Class;
use ignite_core::protocol::Outcome;
use ignite_core::score::BILLIONS_PER_CPU_SECOND;

use crate::builds::Builds;
use crate::builds::inputs::manifest_in_force;
use crate::defects::{Defects, Subject};
use crate::events::{
    CommandId, CommitId, Effects, Event, Logged, MachineId, Part, SessionId, Stage, TicketId,
    TreeId,
};
use crate::rng::Rng;
use crate::scenario::{Report, Scenario};
use crate::snapshot::Snapshot;
use crate::state::{Landing, SimCommit, State};
use crate::time::SimTime;
use crate::world::{CommandSpec, Verb};

use costs::GateCosts;
use select::{FamilyRun, Model, Picked, budget};

pub use land::LandStep;

/// Gate command IDs start here, above the world's and upkeep's, so they never collide.
const ID_BASE: u64 = (1 << 62) + (1 << 60);

/// What the gate part reads about a family from its manifest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FamilyFacts {
    pub always: bool,
    /// Declared `builds = true`: its checks compile the change.
    pub builds: bool,
    pub needs: Vec<String>,
}

/// A change to gate.
#[derive(Clone, Debug, PartialEq)]
pub struct GateRequest {
    pub ticket: TicketId,
    /// The session to wake when the gate ends.
    pub session: Option<SessionId>,
    pub machine: MachineId,
    /// The tree the gate runs in; `None` for a tree whose builds the gate need not account for.
    pub tree: Option<TreeId>,
    /// Which gate of the landing this is, as the log's `GateEnded` says.
    pub attempt: u32,
    /// Changes when the worker changes the ticket's files, which makes earlier results stale.
    pub revision: u32,
    pub areas: Vec<String>,
    pub files: Vec<String>,
    /// The commit of `staging` the change is based on: what the gate judges it against. In
    /// verdict mode the tree's old base, in strict mode the tip it was rebased onto.
    pub base: Option<CommitId>,
    /// A change to Ignite only: it runs the express commands instead of the gate.
    pub express: bool,
    /// For a strict re-gate, the earlier pass whose passed families may be carried over.
    pub carry: Option<Carry>,
    /// The recorded gate's CPU seconds in check commands, by family, for ratio adjustment;
    /// empty for a gate with no history.
    pub recorded: BTreeMap<String, f64>,
}

/// The earlier passed pass of a strict landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carry {
    pub base: Option<CommitId>,
}

impl GateRequest {
    pub fn new(ticket: TicketId, machine: MachineId) -> Self {
        GateRequest {
            ticket,
            session: None,
            machine,
            tree: None,
            attempt: 1,
            revision: 0,
            areas: Vec::new(),
            files: Vec::new(),
            base: None,
            express: false,
            carry: None,
            recorded: BTreeMap::new(),
        }
    }
}

/// What a gate, or the rechecks of a landing, decided.
#[derive(Clone, Debug, Default, PartialEq)]
// Each flag is a separate fact about the gate; no two of them form a state.
#[allow(clippy::struct_excessive_bools)]
pub struct GateOutcome {
    /// The commit of `staging` it judged the change against.
    pub base: Option<CommitId>,
    /// Its commands have ended.
    pub done: bool,
    pub passed: bool,
    pub express: bool,
    /// Every check that ran, in the order they ran, with its cost in billions of instructions.
    pub ran: Vec<(String, f64)>,
    pub failed: Vec<String>,
    pub failed_families: Vec<String>,
    /// Families `report = first` did not run.
    pub stopped: Vec<String>,
    /// Families with a check that ran or was answered from the cache.
    pub judged: BTreeSet<String>,
    /// Affected checks the plan left to tip verification.
    pub left: Vec<String>,
    pub defects: Vec<crate::events::DefectId>,
    /// When each failed family's check batch ended, as far as the gate has run.
    pub failed_at: BTreeMap<String, SimTime>,
    /// This was a landing's recheck, not a gate.
    pub recheck: bool,
}

/// Earlier results for one ticket's revision on one base.
#[derive(Clone, Debug, Default)]
struct Earned {
    revision: u32,
    base: Option<CommitId>,
    passed: BTreeSet<String>,
    scored: BTreeSet<String>,
}

/// The parts of the run a gate reads and changes besides `State`.
pub struct Ctx<'a> {
    pub builds: &'a mut Builds,
    pub defects: &'a mut Defects,
}

/// A running gate or recheck.
#[derive(Debug)]
struct Job {
    req: GateRequest,
    outcome: GateOutcome,
    waiting: BTreeSet<CommandId>,
    /// The check batches, started when the listing and builds are done.
    later: Vec<CommandSpec>,
    /// The family of each running check batch.
    batches: BTreeMap<CommandId, String>,
    /// Pushes the commit when the job passes: `Some(replayed)`.
    lands: Option<bool>,
    scored: BTreeSet<String>,
}

/// The gate part.
#[derive(Debug)]
pub struct Gate {
    families: BTreeMap<String, FamilyFacts>,
    costs: GateCosts,
    rng: Rng,
    next_command: u64,
    next_job: u64,
    jobs: BTreeMap<u64, Job>,
    by_command: BTreeMap<CommandId, u64>,
    outcomes: BTreeMap<TicketId, GateOutcome>,
    landed: BTreeMap<TicketId, CommitId>,
    /// Tickets whose rechecks passed while the landings freeze held them: their verdict stays in
    /// `outcomes`, and the agents part lands them again from it ([`Gate::take_held`]).
    held: BTreeSet<TicketId>,
    earned: BTreeMap<TicketId, Earned>,
    /// Passed checks of landed commits the result cache has not been told of.
    unrecorded: Vec<(String, CommitId)>,
}

impl Gate {
    pub fn new(snapshot: &Snapshot, scenario: &Scenario, seed: u64) -> Self {
        let fit_to = scenario
            .fit_to()
            .unwrap_or(SimTime::from_timestamp(snapshot.meta.window_to));
        let manifest = manifest_in_force(snapshot);
        let families = manifest
            .families
            .iter()
            .map(|(name, declared)| {
                let f = &declared.family;
                (
                    name.clone(),
                    FamilyFacts {
                        always: f.always,
                        builds: f.builds,
                        needs: f.needs.clone(),
                    },
                )
            })
            .collect();
        Gate::with_parts(
            families,
            GateCosts::from_snapshot(snapshot, fit_to),
            Rng::stream(seed, "gate"),
        )
    }

    /// A gate part with the manifests' facts and costs given, for tests.
    pub fn with_parts(families: BTreeMap<String, FamilyFacts>, costs: GateCosts, rng: Rng) -> Self {
        Gate {
            families,
            costs,
            rng,
            next_command: ID_BASE,
            next_job: 0,
            jobs: BTreeMap::new(),
            by_command: BTreeMap::new(),
            outcomes: BTreeMap::new(),
            landed: BTreeMap::new(),
            held: BTreeSet::new(),
            earned: BTreeMap::new(),
            unrecorded: Vec::new(),
        }
    }

    /// The newest gate or recheck of `ticket`, once its commands have ended.
    pub fn outcome(&self, ticket: TicketId) -> Option<&GateOutcome> {
        self.outcomes.get(&ticket)
    }

    /// Whether `ticket`'s rechecks passed while the landings freeze held it, so that nothing was
    /// pushed and its gate's verdict still stands; forgets it.
    pub fn take_held(&mut self, ticket: TicketId) -> bool {
        self.held.remove(&ticket)
    }

    /// The commit `ticket`'s landing pushed.
    pub fn landed(&self, ticket: TicketId) -> Option<CommitId> {
        self.landed.get(&ticket).copied()
    }

    /// The outcome so far of `ticket`'s running gate (not a recheck), whose `failed_at` lists
    /// the failed families whose batches have ended.
    pub fn running(&self, ticket: TicketId) -> Option<&GateOutcome> {
        self.jobs
            .values()
            .find(|j| j.req.ticket == ticket && !j.outcome.recheck)
            .map(|j| &j.outcome)
    }

    /// Starts the gate of `req`: chooses its checks, decides which fail, and starts its
    /// commands. The ticket's session is woken when they end.
    pub fn gate(
        &mut self,
        now: SimTime,
        req: GateRequest,
        ctx: &mut Ctx<'_>,
        state: &mut State,
        fx: &mut Effects,
    ) {
        self.flush(ctx);
        ctx.builds.sync(&state.staging);
        self.outcomes.remove(&req.ticket);
        // A reopened ticket (a redo after a revert) gates again: its earlier landing must not make
        // this attempt's failed rechecks look landed.
        self.landed.remove(&req.ticket);
        // A streamed failure lets the worker ask again while the old gate runs on: the new gate
        // replaces it, and the old one's commands finish unheard.
        self.jobs
            .retain(|_, j| j.req.ticket != req.ticket || j.outcome.recheck);
        self.held.remove(&req.ticket);
        let mut outcome = GateOutcome {
            base: req.base,
            express: req.express,
            ..GateOutcome::default()
        };
        let mut scored = BTreeSet::new();
        let (mut first, mut later) = (Vec::new(), Vec::new());
        if req.express {
            if let Some(cost) = self.costs.express() {
                first.push(self.spec(&req, Verb::Land, None, cost.median_cpu_s, cost.parallel));
            }
        } else {
            let budget = budget(state);
            let picked = self.select(
                &req,
                &*ctx.builds,
                &*ctx.defects,
                state,
                now,
                &budget,
                Model::Scenario,
            );
            let Picked {
                mut families,
                scored: chosen,
                judged,
                left,
                ..
            } = picked;
            scored = chosen;
            outcome.judged = judged;
            outcome.left = left;
            self.adjust_recorded(&req, &mut families, ctx, state, now, &budget);
            (first, later) = self.judge(
                now,
                &req,
                Stage::Gate,
                req.base,
                families,
                ctx,
                state,
                fx,
                &mut outcome,
            );
        }
        self.start(now, req, outcome, first, later, None, scored, state, fx);
    }

    /// Sets the batch cost of each of `families` that `req`'s recorded gate ran, as the module
    /// header's "Recorded gates are ratio-adjusted" says.
    fn adjust_recorded(
        &self,
        req: &GateRequest,
        families: &mut [FamilyRun],
        ctx: &Ctx<'_>,
        state: &State,
        now: SimTime,
        scenario: &Budget,
    ) {
        if req.recorded.is_empty() {
            return;
        }
        let baseline = Scenario::default().land;
        let history = Budget {
            threshold: baseline.gate_threshold,
            seconds: baseline.gate_seconds,
            ..*scenario
        };
        let then: BTreeMap<String, f64> = self
            .select(
                req,
                &*ctx.builds,
                &*ctx.defects,
                state,
                now,
                &history,
                Model::History,
            )
            .families
            .iter()
            .map(|f| (f.name.clone(), f.billions()))
            .collect();
        for family in families {
            let Some(recorded) = req.recorded.get(&family.name) else {
                continue;
            };
            let listing = self.costs.family(&family.name).min_cpu_s;
            let then = then.get(&family.name).copied().unwrap_or(0.0);
            family.cpu_s = Some(costs::adjust(
                (recorded - listing).max(0.0),
                family.billions() / BILLIONS_PER_CPU_SECOND,
                then / BILLIONS_PER_CPU_SECOND,
            ));
        }
    }

    /// Decides which of `families`' checks fail on `req`'s tree at `base`, records the runs, and
    /// returns the commands: listings and builds first, check batches second.
    #[allow(clippy::too_many_arguments)]
    fn judge(
        &mut self,
        now: SimTime,
        req: &GateRequest,
        found_in: Stage,
        base: Option<CommitId>,
        mut families: Vec<FamilyRun>,
        ctx: &mut Ctx<'_>,
        state: &mut State,
        fx: &mut Effects,
        outcome: &mut GateOutcome,
    ) -> (Vec<CommandSpec>, Vec<CommandSpec>) {
        families.sort_by(|a, b| {
            a.per_failure()
                .total_cmp(&b.per_failure())
                .then(a.name.cmp(&b.name))
        });
        let subject = Subject::Tree {
            base,
            ticket: req.ticket,
        };
        let stop_at_first = state.scenario.land.report == Report::First;
        let (mut running, mut listed) = (Vec::new(), Vec::new());
        let mut stopped = false;
        for family in families {
            listed.push(family.name.clone());
            if stopped {
                outcome.stopped.push(family.name);
                continue;
            }
            let mut failed_here = false;
            for (check, billions) in &family.checks {
                let failing = ctx.defects.failing(state, subject, check);
                let inherited = base
                    .map(|b| ctx.defects.failing(state, Subject::Commit(b), check))
                    .unwrap_or_default();
                let fresh: Vec<_> = failing.iter().filter(|d| !inherited.contains(d)).collect();
                let broken =
                    !fresh.is_empty() && ctx.defects.run(now, found_in, subject, check, state, fx);
                if broken {
                    outcome.defects.extend(fresh.iter().map(|d| **d));
                }
                let failed = ctx.defects.verdict(check, broken, &mut self.rng) == Outcome::Fail;
                outcome.ran.push((check.clone(), *billions));
                if failed {
                    outcome.failed.push(check.clone());
                    failed_here = true;
                }
                for area in &req.areas {
                    state.checks.record(check, area, failed);
                }
            }
            if failed_here {
                outcome.failed_families.push(family.name.clone());
                stopped = stop_at_first;
            }
            running.push(family);
        }
        outcome.defects.sort();
        outcome.defects.dedup();

        let mut first = Vec::new();
        for name in &listed {
            let startup = self.costs.family(name);
            if startup.min_cpu_s > 0.0 {
                first.push(self.spec(
                    req,
                    Verb::Check,
                    Some(name),
                    startup.min_cpu_s,
                    startup.parallel,
                ));
            }
        }
        let products: BTreeSet<String> = running
            .iter()
            .filter_map(|f| self.families.get(&f.name))
            .flat_map(|f| f.needs.iter().cloned())
            .collect();
        let at = state.tip().unwrap_or(CommitId(0));
        if let Some(tree) = req.tree {
            for product in products {
                let share = self
                    .families
                    .iter()
                    .filter(|(_, f)| f.needs.contains(&product))
                    .map(|(name, _)| state.scenario.checks.build_share(name))
                    .fold(None, |most: Option<f64>, s| {
                        Some(most.map_or(s, |m| m.max(s)))
                    })
                    .unwrap_or(1.0);
                let (cpu_s, parallel) = ctx.builds.build_cost(&product, tree, at, share);
                ctx.builds.trees.built(tree, &product, at);
                if cpu_s > 0.0 {
                    let mut spec = self.spec(req, Verb::Build, None, cpu_s, parallel);
                    spec.tree = Some(tree);
                    first.push(spec);
                }
            }
        }
        let mut later = Vec::new();
        for family in &running {
            let cpu_s = family
                .cpu_s
                .unwrap_or(family.billions() / BILLIONS_PER_CPU_SECOND);
            if cpu_s > 0.0 {
                let parallel = self.costs.family(&family.name).parallel;
                later.push(self.spec(req, Verb::Check, Some(&family.name), cpu_s, parallel));
            }
        }
        (first, later)
    }

    /// Starts `first`, and `later` when `first` is done; ends the job at once when both are empty.
    #[allow(clippy::too_many_arguments)]
    fn start(
        &mut self,
        now: SimTime,
        req: GateRequest,
        outcome: GateOutcome,
        mut first: Vec<CommandSpec>,
        mut later: Vec<CommandSpec>,
        lands: Option<bool>,
        scored: BTreeSet<String>,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let mut batches = BTreeMap::new();
        if first.is_empty() {
            std::mem::swap(&mut first, &mut later);
            batches = batch_families(&first);
        }
        let id = self.next_job;
        self.next_job += 1;
        let job = Job {
            req,
            outcome,
            waiting: first.iter().map(|s| s.id).collect(),
            later,
            batches,
            lands,
            scored,
        };
        if first.is_empty() {
            self.complete(now, job, state, fx);
            return;
        }
        for spec in first {
            self.by_command.insert(spec.id, id);
            fx.start(spec);
        }
        self.jobs.insert(id, job);
    }

    /// A command of a job ended: starts the next phase or ends the job.
    fn command_done(
        &mut self,
        now: SimTime,
        command: CommandId,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let Some(id) = self.by_command.remove(&command) else {
            return;
        };
        let Some(job) = self.jobs.get_mut(&id) else {
            return;
        };
        job.waiting.remove(&command);
        if let Some(family) = job.batches.remove(&command)
            && job.outcome.failed_families.contains(&family)
        {
            job.outcome.failed_at.insert(family, now);
        }
        if !job.waiting.is_empty() {
            return;
        }
        if job.later.is_empty() {
            let job = self.jobs.remove(&id).expect("the job was just found");
            self.complete(now, job, state, fx);
            return;
        }
        let later = std::mem::take(&mut job.later);
        job.waiting = later.iter().map(|s| s.id).collect();
        job.batches = batch_families(&later);
        for spec in later {
            self.by_command.insert(spec.id, id);
            fx.start(spec);
        }
    }

    /// Ends a job: logs the gate, remembers what passed, lands the commit of a recheck that
    /// passed, and wakes the session.
    fn complete(&mut self, now: SimTime, job: Job, state: &mut State, fx: &mut Effects) {
        let Job {
            req,
            mut outcome,
            lands,
            scored,
            ..
        } = job;
        outcome.done = true;
        outcome.passed = outcome.failed.is_empty();
        for family in &outcome.failed_families {
            outcome.failed_at.entry(family.clone()).or_insert(now);
        }
        fx.log(
            now,
            Logged::GateEnded {
                ticket: req.ticket,
                attempt: req.attempt,
                failures: u32::try_from(outcome.failed.len()).unwrap_or(u32::MAX),
            },
        );
        if !outcome.recheck {
            let passed = outcome
                .ran
                .iter()
                .filter(|(c, _)| !outcome.failed.contains(c))
                .map(|(c, _)| c.clone())
                .collect();
            self.earned.insert(
                req.ticket,
                Earned {
                    revision: req.revision,
                    base: req.base,
                    passed,
                    scored,
                },
            );
        }
        if let (Some(replayed), true) = (lands, outcome.passed) {
            if !state.landing_allowed(req.ticket) {
                // A freeze began while the rechecks ran. `ignite land` tests the emergency
                // before it pushes, so nothing lands; the gate's verdict stays, and the next
                // `land` rechecks it over whatever landed meanwhile.
                self.held.insert(req.ticket);
                if let Some(session) = req.session {
                    fx.schedule(now, Event::AgentWake(session));
                }
                return;
            }
            self.push(now, &req, &outcome, replayed, state, fx);
        }
        self.outcomes.insert(req.ticket, outcome);
        if let Some(session) = req.session {
            fx.schedule(now, Event::AgentWake(session));
        }
    }

    /// Pushes `req`'s commit onto `staging`, logs the landing and announces it.
    fn push(
        &mut self,
        now: SimTime,
        req: &GateRequest,
        outcome: &GateOutcome,
        replayed: bool,
        state: &mut State,
        fx: &mut Effects,
    ) -> CommitId {
        let id = CommitId(u32::try_from(state.staging.len()).unwrap_or(u32::MAX));
        state.staging.push(SimCommit {
            id,
            landing: Landing::Ticket {
                ticket: req.ticket,
                replayed,
            },
            areas: req.areas.clone(),
            files: req.files.clone(),
            defects: Vec::new(),
            at: now,
        });
        fx.log(
            now,
            Logged::Landed {
                ticket: req.ticket,
                commit: id,
            },
        );
        fx.schedule(now, Event::StagingMoved(id));
        self.landed.insert(req.ticket, id);
        for (check, _) in &outcome.ran {
            if !outcome.failed.contains(check) {
                self.unrecorded.push((check.clone(), id));
            }
        }
        id
    }

    /// Tells the result cache about the checks of landed commits.
    fn flush(&mut self, ctx: &mut Ctx<'_>) {
        for (check, commit) in self.unrecorded.drain(..) {
            ctx.builds.cache.record_run(&check, commit);
        }
    }

    fn spec(
        &mut self,
        req: &GateRequest,
        verb: Verb,
        family: Option<&str>,
        cpu_s: f64,
        parallel: f64,
    ) -> CommandSpec {
        let id = CommandId(self.next_command);
        self.next_command += 1;
        CommandSpec {
            id,
            machine: req.machine,
            class: Class::Land,
            urgency: None,
            verb,
            family: family.map(str::to_owned),
            ticket: Some(req.ticket),
            session: req.session,
            tree: req.tree,
            cores_asked: parallel.ceil().max(1.0) as u32,
            cpu_s,
            max_parallel: parallel,
            shrinks: false,
            on_tip_reserve: false,
            resources: Vec::new(),
        }
    }
}

/// The family of each check batch among `specs`.
fn batch_families(specs: &[CommandSpec]) -> BTreeMap<CommandId, String> {
    specs
        .iter()
        .filter_map(|s| Some((s.id, s.family.clone()?)))
        .collect()
}

impl Part for Gate {
    fn handle(&mut self, now: SimTime, ev: &Event, state: &mut State, fx: &mut Effects) {
        if let Event::CommandDone(id) = ev {
            self.command_done(now, *id, state, fx);
        }
    }
}
