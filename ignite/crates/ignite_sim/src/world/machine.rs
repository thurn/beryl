//! One simulated machine: its `sched::Ledger`, the commands waiting for and holding its grants,
//! and the CPU work each running command has left.
//!
//! The ledger is driven as `ignite_daemon::sched::Scheduler` drives it: `enqueue` and `step`
//! when a request arrives (`Scheduler::try_acquire`), `release` and `step` when a command ends
//! (`Scheduler::release`), and `observe_use` for each grant then `observe` with the machine's
//! busy fraction at each reading (`Scheduler::sample`). Granted, resized and stopped grants are
//! applied as `Scheduler::advance` applies them. Nothing here decides who gets cores.

use std::collections::BTreeMap;

use ignite_core::capacity::{MachineFacts, derive};
use ignite_core::config::Os;
use ignite_core::ids::TicketId as CoreTicketId;
use ignite_core::protocol::Class;
use ignite_core::traits::Reserve;
use ignite_daemon::sched::{GrantRequest, Ledger, Limits, SAMPLE_EVERY, effective_cores};

use super::{CommandSpec, SimMachine, Verb};
use crate::events::{Effects, Event, Logged, MachineId};
use crate::scenario::{MachineState, Scenario, TipCores};
use crate::snapshot::{self, Snapshot};
use crate::state::State;
use crate::time::{SimTime, Span};

/// CPU seconds of work left below which a command counts as finished, to absorb rounding.
const DONE_EPSILON: f64 = 1e-6;

/// How many times one service steps the ledger again after stopping `idle` work, whose freed
/// cores the same moment's waiters may take. A step that stops nothing ends the loop sooner.
const MAX_RESTEPS: usize = 8;

/// A command asked for and not granted yet.
#[derive(Clone, Debug)]
struct Asked {
    spec: CommandSpec,
    at: SimTime,
}

/// A command holding a grant.
#[derive(Clone, Debug)]
struct Running {
    spec: CommandSpec,
    asked: SimTime,
    started: SimTime,
    cores: u32,
    /// CPU seconds of work left, on a machine of speed 1.0.
    left: f64,
    /// CPU seconds used so far.
    used: f64,
    /// When `left` and `used` were last brought up to date.
    at: SimTime,
    /// The last two readings of `used` handed to the ledger, oldest first.
    readings: [Option<(SimTime, f64)>; 2],
}

impl Running {
    /// Cores in use: the grant, up to what the command can use at once.
    fn rate(&self) -> f64 {
        let parallel = if self.spec.max_parallel.is_finite() && self.spec.max_parallel > 0.0 {
            self.spec.max_parallel
        } else {
            1.0
        };
        f64::from(self.cores).min(parallel)
    }

    /// The cores the ledger counts this grant as using at its last reading, as
    /// `GrantUse::latest` gives them, or all its cores before two readings.
    fn measured(&self) -> f64 {
        match self.readings {
            [Some((t0, u0)), Some((t1, u1))] if t1 > t0 => ((u1 - u0) / t1.secs_since(t0)).max(0.0),
            _ => f64::from(self.cores),
        }
    }

    fn read(&mut self, now: SimTime) {
        if self.readings[1].is_some_and(|(at, _)| at >= now) {
            return;
        }
        self.readings = [self.readings[1], Some((now, self.used))];
    }
}

/// One machine of the run.
pub(super) struct Node {
    machine: SimMachine,
    /// The snapshot's row, for overrides that a `[[change]]` sets or clears.
    row: snapshot::Machine,
    ledger: Ledger,
    /// Requests in the ledger not granted yet, by ledger ID.
    asked: BTreeMap<u64, Asked>,
    running: BTreeMap<u64, Running>,
    /// Requests asked of the machine while it was off.
    parked: Vec<Asked>,
    outside: f64,
    /// The snapshot's outside load rows for this machine, in time order, and the next to apply.
    loads: Vec<(SimTime, f64)>,
    next_load: usize,
    /// The snapshot's state spans for this machine: begin, end and state.
    spans: Vec<(SimTime, Option<SimTime>, MachineState)>,
    override_state: Option<MachineState>,
    sample_every: Span,
    next_sample: Option<SimTime>,
    /// The earliest moment a `LoadSample` for this machine is scheduled and not yet handled.
    wake: Option<SimTime>,
    /// The next once-a-second step while a request waits, as the daemon's sampler steps.
    next_tick: Option<SimTime>,
    /// Something the ledger reads changed since its last step: a request, a release or a
    /// reading. A wake-up that changed nothing does not step, since the daemon would not.
    dirty: bool,
}

impl Node {
    pub(super) fn new(
        id: MachineId,
        row: &snapshot::Machine,
        snapshot: &Snapshot,
        scenario: &Scenario,
    ) -> Self {
        let mine = |name: &str| name == row.name;
        let mut loads: Vec<(SimTime, f64)> = snapshot
            .outside_load
            .iter()
            .filter(|l| mine(&l.machine))
            .map(|l| (SimTime::from_timestamp(l.at), l.outside_cores.max(0.0)))
            .collect();
        loads.sort_by_key(|&(at, _)| at);
        let mut spans: Vec<(SimTime, Option<SimTime>, MachineState)> = snapshot
            .machine_states
            .iter()
            .filter(|s| mine(&s.machine))
            .map(|s| {
                (
                    SimTime::from_timestamp(s.began),
                    s.ended.map(SimTime::from_timestamp),
                    parse_state(&s.state),
                )
            })
            .collect();
        spans.sort_by_key(|&(began, _, _)| began);
        let over = scenario.fleet.machine.get(&row.name);
        let physical = over.and_then(|o| o.cores).unwrap_or(row.physical_cores);
        let logical = over.and_then(|o| o.cores).unwrap_or(row.logical_cores);
        let facts = MachineFacts {
            os: parse_os(&row.os),
            logical_cores: logical,
            physical_cores: physical,
            memory_mb: row.memory_mb,
            disk_total_gb: 0,
        };
        let mut derived = derive(&facts);
        derived.tip_build_cores = match scenario.tip.tip_build_cores {
            TipCores::Cores(cores) => cores,
            TipCores::Derived(_) => row.tip_build_cores,
        };
        if row.kind == "cloud" {
            // As `capacity::derive_for_cloud`: a container keeps no cores back.
            derived.express_cores = 0;
            derived.tip_build_cores = 0;
        }
        let cores = effective_cores(&facts);
        let limits = Limits::from_cores(cores, &derived, BTreeMap::new());
        let mut node = Node {
            machine: SimMachine {
                id,
                name: row.name.clone(),
                cores,
                workers: row.worker_slots,
                speed: row.speed,
            },
            row: row.clone(),
            ledger: Ledger::new(limits),
            asked: BTreeMap::new(),
            running: BTreeMap::new(),
            parked: Vec::new(),
            outside: 0.0,
            loads,
            next_load: 0,
            spans,
            override_state: None,
            sample_every: Span::seconds(5),
            next_sample: None,
            wake: None,
            next_tick: None,
            dirty: false,
        };
        node.apply(scenario);
        node
    }

    pub(super) fn machine(&self) -> &SimMachine {
        &self.machine
    }

    /// The scenario's overrides that may change during a run: workers, speed, state and the
    /// sampling interval.
    fn apply(&mut self, scenario: &Scenario) {
        let over = scenario.fleet.machine.get(&self.row.name);
        self.machine.workers = over
            .and_then(|o| o.workers)
            .unwrap_or(self.row.worker_slots);
        self.machine.speed = over.and_then(|o| o.speed).unwrap_or(self.row.speed);
        self.override_state = over.and_then(|o| o.state);
        self.sample_every = Span::from_secs_f64(scenario.world.sample_seconds).max(Span(1));
    }

    /// Applies a changed scenario from `now`: work done so far ran at the old speed.
    pub(super) fn rescenario(&mut self, now: SimTime, scenario: &Scenario) {
        self.advance(now);
        self.apply(scenario);
    }

    pub(super) fn state_at(&self, now: SimTime) -> MachineState {
        if let Some(state) = self.override_state {
            return state;
        }
        self.spans
            .iter()
            .rev()
            .find(|&&(began, ended, _)| began <= now && ended.is_none_or(|e| now < e))
            .map_or(MachineState::Active, |&(_, _, state)| state)
    }

    /// A `LoadSample` for this machine is being handled at `now`.
    pub(super) fn woken(&mut self, now: SimTime) {
        if self.wake == Some(now) {
            self.wake = None;
        }
    }

    /// Adds `spec` to the ledger's queue, or parks it while the machine is off.
    pub(super) fn ask(&mut self, now: SimTime, spec: CommandSpec, state: &State) {
        let asked = Asked { spec, at: now };
        if self.state_at(now) == MachineState::Off {
            self.parked.push(asked);
        } else {
            self.enqueue(asked, state);
        }
    }

    fn enqueue(&mut self, asked: Asked, state: &State) {
        let id = self
            .ledger
            .enqueue(request(&asked.spec, state), asked.at.timestamp());
        self.asked.insert(id, asked);
        self.dirty = true;
    }

    /// Brings the machine up to `now`: work done, outside load, readings, finished commands,
    /// the ledger's decisions, and the next moment it needs attention.
    pub(super) fn service(&mut self, now: SimTime, state: &mut State, fx: &mut Effects) {
        self.advance(now);
        let mut observe = false;
        while let Some(&(at, cores)) = self.loads.get(self.next_load) {
            if at > now {
                break;
            }
            self.outside = cores;
            self.next_load += 1;
            observe = true;
        }
        if self.running.is_empty() {
            self.next_sample = None;
        } else if self.next_sample.is_some_and(|t| t <= now) {
            let at = now.timestamp();
            for (&id, run) in &mut self.running {
                run.read(now);
                self.ledger.observe_use(id, at, run.used);
            }
            self.next_sample = Some(now + self.sample_every);
            observe = true;
        }
        if observe {
            self.ledger.observe(Some(self.busy_fraction()), None);
            self.dirty = true;
        }
        let done: Vec<u64> = self
            .running
            .iter()
            .filter(|(_, r)| r.left <= DONE_EPSILON)
            .map(|(&id, _)| id)
            .collect();
        for id in done {
            self.end(id, now, false, fx);
        }
        if self.state_at(now) == MachineState::Off {
            // Withdraw what still waits, so a grant freed after the machine went off starts
            // nothing. Each keeps the moment it was first asked for, and so its place.
            for (id, asked) in std::mem::take(&mut self.asked) {
                self.ledger.release(id);
                self.parked.push(asked);
            }
            self.parked.sort_by_key(|asked| asked.at);
        } else {
            for asked in std::mem::take(&mut self.parked) {
                self.enqueue(asked, state);
            }
        }
        if self.next_tick.is_some_and(|t| t <= now) {
            self.next_tick = None;
            self.dirty = true;
        }
        if self.dirty {
            self.step(now, fx);
            self.dirty = false;
        }
        if self.asked.is_empty() {
            self.next_tick = None;
        } else {
            self.next_tick
                .get_or_insert(now + Span(SAMPLE_EVERY.as_millis() as u64));
        }
        let busy: f64 = self.running.values().map(Running::rate).sum::<f64>() + self.outside;
        state.busy_cores.insert(self.machine.id, busy);
        self.plan(now, fx);
    }

    /// Steps the ledger at `now` and applies what it decided, stepping again while it stops
    /// `idle` work, whose cores the moment's waiters may then take.
    fn step(&mut self, now: SimTime, fx: &mut Effects) {
        let at = now.timestamp();
        for _ in 0..MAX_RESTEPS {
            let step = self.ledger.step(at);
            for grant in step.granted {
                let Some(asked) = self.asked.remove(&grant.id) else {
                    continue;
                };
                let mut run = Running {
                    left: asked.spec.cpu_s.max(0.0),
                    spec: asked.spec,
                    asked: asked.at,
                    started: now,
                    cores: grant.cores,
                    used: 0.0,
                    at: now,
                    readings: [None, None],
                };
                // The command's first reading: no CPU used yet.
                run.read(now);
                self.ledger.observe_use(grant.id, at, 0.0);
                self.running.insert(grant.id, run);
                self.next_sample.get_or_insert(now + self.sample_every);
            }
            for (id, cores) in step.resized {
                if let Some(run) = self.running.get_mut(&id) {
                    run.cores = cores;
                }
            }
            if step.stop.is_empty() {
                return;
            }
            for id in step.stop {
                self.end(id, now, true, fx);
            }
        }
    }

    /// Ends a running command at `now`: releases its grant, logs it and tells the other parts.
    fn end(&mut self, id: u64, now: SimTime, stopped: bool, fx: &mut Effects) {
        self.ledger.release(id);
        self.dirty = true;
        let Some(run) = self.running.remove(&id) else {
            return;
        };
        let command = run.spec.id;
        let used = run.used;
        fx.log(
            now,
            Logged::CommandFinished {
                queued_s: run.started.secs_since(run.asked),
                started: run.started,
                cpu_s: run.used,
                spec: run.spec,
            },
        );
        if stopped {
            // Scheduled first, so a part that needs the CPU used sees it before `CommandDone`
            // (the queue breaks ties by scheduling order).
            fx.schedule(
                now,
                Event::CommandStopped {
                    id: command,
                    cpu_s: used,
                },
            );
        }
        fx.schedule(now, Event::CommandDone(command));
    }

    /// Moves every running command's work forward to `now` at its current rate.
    fn advance(&mut self, now: SimTime) {
        let speed = self.machine.speed;
        for run in self.running.values_mut() {
            let seconds = now.secs_since(run.at);
            let rate = run.rate();
            run.used += rate * seconds;
            run.left -= rate * speed * seconds;
            run.at = now;
        }
    }

    /// The fraction of the machine's cores busy: what the ledger counts its grants as using at
    /// their last readings, plus the load from outside Ignite, as `Scheduler::sample` reads it
    /// from the host.
    fn busy_fraction(&self) -> f64 {
        let ours: f64 = self.running.values().map(Running::measured).sum();
        let cores = f64::from(self.ledger.limits().machine_cores().max(1));
        (ours + self.outside) / cores
    }

    /// Schedules a `LoadSample` at the next moment the machine needs attention: a command's
    /// finish, a reading, an outside load row, a state change that lets parked work start, or
    /// the next once-a-second step while a request waits.
    fn plan(&mut self, now: SimTime, fx: &mut Effects) {
        let speed = self.machine.speed;
        let finishes = self.running.values().filter_map(|run| {
            let rate = run.rate() * speed;
            if run.left <= DONE_EPSILON {
                return Some(now);
            }
            (rate > 0.0).then(|| {
                let ms = (run.left / rate * 1000.0 - 1e-6).ceil().max(1.0);
                run.at + Span(ms as u64)
            })
        });
        let load = self.loads.get(self.next_load).map(|&(at, _)| at);
        let unpark = if self.parked.is_empty() {
            None
        } else {
            self.spans
                .iter()
                .flat_map(|&(began, ended, _)| [Some(began), ended])
                .flatten()
                .filter(|&t| t > now)
                .min()
        };
        let next = finishes
            .chain(
                [self.next_sample, load, unpark, self.next_tick]
                    .into_iter()
                    .flatten(),
            )
            .min();
        if let Some(next) = next
            && self.wake.is_none_or(|w| next < w)
        {
            self.wake = Some(next);
            fx.schedule(next, Event::LoadSample(self.machine.id));
        }
    }
}

/// The daemon's request for `spec`.
fn request(spec: &CommandSpec, state: &State) -> GrantRequest {
    let reserve = spec.on_tip_reserve.then_some(if spec.verb == Verb::Build {
        Reserve::TipBuild
    } else {
        Reserve::TipRound
    });
    let priority_ticket = spec
        .ticket
        .filter(|&t| {
            spec.class == Class::Agent
                && (state.regressions.iter().any(|r| r.ticket == t)
                    || (state.justiciar == Some(t) && state.is_open(t)))
        })
        .and_then(|t| state.tickets.get(&t))
        .and_then(|t| CoreTicketId::new(t.name.clone()).ok());
    GrantRequest {
        class: spec.class,
        cores: spec.cores_asked,
        resources: spec.resources.clone(),
        memory_mb: None,
        shrinks: spec.shrinks,
        grows: false,
        cores_file: None,
        reserve,
        priority_ticket,
        urgency: spec.urgency.or_else(|| {
            spec.ticket
                .filter(|_| matches!(spec.class, Class::Agent | Class::Land))
                .and_then(|t| state.ticket_urgency(t))
        }),
    }
}

fn parse_state(text: &str) -> MachineState {
    match text {
        "off" => MachineState::Off,
        "checks-only" => MachineState::ChecksOnly,
        _ => MachineState::Active,
    }
}

fn parse_os(text: &str) -> Os {
    match text {
        "macos" => Os::Macos,
        "windows" => Os::Windows,
        _ => Os::Linux,
    }
}
