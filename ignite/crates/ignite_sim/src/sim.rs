//! The main loop: pops events in order and hands each to every part, starting the commands the
//! parts ask for, until [`Event::End`] at the end of the measured window.
//!
//! The run starts at the snapshot's warm-up start (or the window's start, if earlier), so parts
//! can fill their records before the measured window begins; metrics read only the measured
//! window. The agents part puts the snapshot's open tickets in the state at the first event, and
//! the check book is seeded here ([`check_book`]). A `[[change]]` takes effect at its time, or at
//! the run's start when it is earlier.
//!
//! Each event goes to the parts in a fixed order: the world (which ends commands), builds,
//! agents, then the gates workers asked for ([`gates`]), the gate part, the answers to finished
//! gates, the tip part (through [`Tip::step`], which needs the defects and builds parts), defects
//! (which introduce the defects of commits that landed in this event) and upkeep.
//!
//! Every run prints one line on stderr: its wall time, the events it handled and the wall time
//! each part's `handle` took, so a slow part shows on every run. It is the only use of wall time,
//! and it never reaches the log or the metrics.
//!
//! Assumptions:
//!
//! - **The check book as it stood.** Each check of the snapshot is in the book with its
//!   recorded median cost and its runs and failures per area (`check_areas`, which the
//!   extraction sums over the snapshot's whole span: the hub keeps no per-day area counts). It
//!   is on when its state at the warm-up's start was `on`: the newest `check_states` row at or
//!   before then, else the `previous` state of its first later row, else its recorded state.
//!   Later recorded state changes are not replayed, since the run's own justiciar and
//!   exploration decide what to switch.
//! - **Cost units.** A check recorded in `instructions` costs billions of instructions; any
//!   other unit is CPU seconds.

pub mod batch;
mod gates;
pub mod validate;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ignite_core::score::{AreaRecord, Cost};

use crate::agents::Agents;
use crate::builds::Builds;
use crate::defects::Defects;
use crate::events::{Effects, Event, EventQueue, LogRow, Part};
use crate::gate::Gate;
use crate::scenario::{Scenario, ScenarioError};
use crate::snapshot::Snapshot;
use crate::state::{CheckBook, CheckRecord, State};
use crate::time::SimTime;
use crate::tip::{Tip, TipParts};
use crate::upkeep::Upkeep;
use crate::world::World;

pub use gates::Gates;

/// What one run produced.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub log: Vec<LogRow>,
    /// Events handled, including the last.
    pub events: u64,
    pub started: SimTime,
    pub ended: SimTime,
}

/// Every part of one run.
struct Parts {
    world: World,
    builds: Builds,
    agents: Agents,
    gates: Gates,
    gate: Gate,
    tip: Tip,
    defects: Defects,
    upkeep: Upkeep,
}

impl Parts {
    fn new(snapshot: &Snapshot, scenario: &Scenario, seed: u64) -> Self {
        Parts {
            world: World::new(snapshot, scenario, seed),
            builds: Builds::new(snapshot, scenario, seed),
            agents: Agents::new(snapshot, scenario, seed),
            gates: Gates::new(snapshot),
            gate: Gate::new(snapshot, scenario, seed),
            tip: Tip::new(snapshot, scenario, seed),
            defects: Defects::new(snapshot, scenario, seed),
            upkeep: Upkeep::new(snapshot, scenario, seed),
        }
    }

    /// Hands `event` to every part in order, adding the wall time each part takes to `clock`.
    fn handle(
        &mut self,
        now: SimTime,
        event: &Event,
        state: &mut State,
        fx: &mut Effects,
        clock: &mut PartClock,
    ) {
        clock.time(0, || self.world.handle(now, event, state, fx));
        clock.time(1, || self.builds.handle(now, event, state, fx));
        clock.time(2, || self.agents.handle(now, event, state, fx));
        clock.time(3, || {
            self.gates.take(
                now,
                &mut self.gate,
                &mut self.builds,
                &mut self.defects,
                state,
                fx,
            );
        });
        clock.time(4, || self.gate.handle(now, event, state, fx));
        clock.time(5, || {
            self.gates.poll(
                now,
                &mut self.gate,
                &mut self.builds,
                &mut self.defects,
                state,
                fx,
            );
        });
        let mut parts = TipParts {
            defects: &mut self.defects,
            builds: &mut self.builds,
        };
        clock.time(6, || self.tip.step(now, event, state, &mut parts, fx));
        clock.time(7, || self.defects.handle(now, event, state, fx));
        clock.time(8, || self.upkeep.handle(now, event, state, fx));
    }
}

/// The wall time each part's `handle` took over a run, for the line [`run`] prints on stderr.
/// Wall time never reaches the log or the metrics, so a run's output does not depend on it.
struct PartClock {
    spent: [Duration; PartClock::NAMES.len()],
}

impl PartClock {
    /// The parts, in the order [`Parts::handle`] calls them: `take` and `poll` are the gates
    /// workers asked for and the answers to finished gates.
    const NAMES: [&str; 9] = [
        "world", "builds", "agents", "take", "gate", "poll", "tip", "defects", "upkeep",
    ];

    fn new() -> Self {
        PartClock {
            spent: [Duration::ZERO; Self::NAMES.len()],
        }
    }

    fn time(&mut self, part: usize, f: impl FnOnce()) {
        let started = Instant::now();
        f();
        self.spent[part] += started.elapsed();
    }

    /// `seed 7: 8.21 s, 123456 events; world 0.10 s, builds 0.32 s, ...`
    fn line(&self, seed: u64, wall: Duration, events: u64) -> String {
        let parts: Vec<String> = Self::NAMES
            .iter()
            .zip(&self.spent)
            .map(|(name, d)| format!("{name} {:.2} s", d.as_secs_f64()))
            .collect();
        format!(
            "ignite-sim: seed {seed}: {:.2} s, {events} events; {}",
            wall.as_secs_f64(),
            parts.join(", ")
        )
    }
}

/// Runs `scenario` over `snapshot` with `seed`.
pub fn run(snapshot: &Snapshot, scenario: &Scenario, seed: u64) -> Result<Outcome, ScenarioError> {
    let (from, to) = scenario.window()?;
    let started = SimTime::from_timestamp(snapshot.meta.warmup_from).min(from);
    let mut queue = EventQueue::new();
    for (at, index) in scenario.timeline()? {
        queue.push(at.max(started), Event::ScenarioChange(index));
    }
    // The first event: every part primes itself at the first event it sees, and upkeep's passes
    // start here.
    queue.push(started, Event::UpkeepPass);
    queue.push(to, Event::End);

    let mut state = State::new(scenario.clone());
    state.checks = check_book(snapshot);
    let wall = Instant::now();
    let mut clock = PartClock::new();
    let mut parts = Parts::new(snapshot, scenario, seed);
    let mut log = Vec::new();
    let mut events = 0;
    let mut now = started;
    while let Some((at, event)) = queue.pop() {
        now = at;
        events += 1;
        if let Event::ScenarioChange(index) = event {
            // The change's settings are applied to the scenario in force, so changes add up.
            state.scenario = state.scenario.with_change(index)?;
            state.timeline += 1;
        }
        let mut fx = Effects::default();
        parts.handle(now, &event, &mut state, &mut fx, &mut clock);
        // Starting a command can ask for more (a scheduler that starts it at once logs it).
        while !fx.start.is_empty() {
            for spec in std::mem::take(&mut fx.start) {
                parts.world.start(now, spec, &mut state, &mut fx);
            }
        }
        for (at, next) in fx.at {
            queue.push(at.max(now), next);
        }
        log.extend(fx.log);
        if event == Event::End {
            break;
        }
    }
    // On stderr, so that `--json` output stays the same from run to run.
    eprintln!("{}", clock.line(seed, wall.elapsed(), events));
    Ok(Outcome {
        log,
        events,
        started,
        ended: now,
    })
}

/// The check book at the snapshot's warm-up start (see the module's assumptions).
pub fn check_book(snapshot: &Snapshot) -> CheckBook {
    let warmup = snapshot.meta.warmup_from;
    let mut areas: BTreeMap<&str, BTreeMap<String, AreaRecord>> = BTreeMap::new();
    for row in &snapshot.check_areas {
        if let Some(check) = &row.check_name {
            let entry = areas
                .entry(check.as_str())
                .or_default()
                .entry(row.area.clone())
                .or_default();
            entry.runs += row.runs;
            entry.failures += row.failures;
        }
    }
    // Each check's state changes, gathered once: a snapshot holds hundreds of thousands of checks.
    let mut states: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for change in &snapshot.check_states {
        states
            .entry(change.check_name.as_str())
            .or_default()
            .push(change);
    }
    let mut book = CheckBook::default();
    for check in &snapshot.checks {
        let mut changes = states.remove(check.name.as_str()).unwrap_or_default();
        changes.sort_by_key(|c| SimTime::from_timestamp(c.at));
        let start = SimTime::from_timestamp(warmup);
        let at_start = changes
            .iter()
            .rev()
            .find(|c| SimTime::from_timestamp(c.at) <= start)
            .map(|c| c.state.as_str())
            .or_else(|| changes.first().map(|c| c.previous.as_str()))
            .unwrap_or(check.state.as_str());
        let median = check.median_cost.unwrap_or(0.0);
        book.insert(
            check.name.clone(),
            CheckRecord {
                family: check.family.clone(),
                cost: if check.unit == "instructions" {
                    Cost::Billions(median)
                } else {
                    Cost::CpuSeconds(median)
                },
                areas: areas.remove(check.name.as_str()).unwrap_or_default(),
                on: at_start == "on",
                protected: check.protected,
            },
        );
    }
    book
}
