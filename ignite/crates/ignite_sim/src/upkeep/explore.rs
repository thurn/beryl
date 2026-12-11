//! Exploration: `idle` class commands that fill cores nobody else wants and detect escaped
//! defects.
//!
//! Assumptions:
//!
//! - A command is one 10-minute slice (`SLICE_S`) on as many whole cores as the machine has idle
//!   under the 70% busy cap, and a machine has at most one such command at a time. The snapshot
//!   has no record of exploration commands' sizes (its `explore` table is empty), so the slice
//!   is a choice, short enough that the cap is re-checked often.
//! - `State::busy_cores` is the whole machine's busy cores, this part's commands included, so a
//!   machine whose exploration command is running has less headroom and gets no second command.
//!   The idle cores a pass logs (`IdleCapacity::available_cores`) are the headroom before
//!   exploration: the busy cores minus this part's own running commands, so that a yield can be
//!   judged against what was there to fill rather than what was left over.
//! - Cores and state come from `State::fleet`, which the world refreshes at each upkeep pass from
//!   its machines (the scenario's `[fleet]` `cores` and `state` overrides applied). A machine
//!   that is `off`, or is absent from it, gets no new command. Which machines are `fleet` (not
//!   cloud) comes from the snapshot.
//! - A command the ledger stops early (`Event::CommandStopped`) earns only the CPU seconds it
//!   used, which the event carries; a command that ends by itself earns its whole slice.
//! - Every defect that is on `staging`, not fixed and not yet detected has escaped. A slice of
//!   `h` CPU-hours detects each one with probability `1 - (1 - yield)^h`, which is `yield` for
//!   one CPU-hour and exactly 1 at yield 1. Detection is logged as found by exploration; it files
//!   no ticket, because "Exploration checks" says a finding blocks nothing and waits for approval.
//! - **Fit window.** The snapshot's yield reads only `explore` rows of days before `sim.fit_to`
//!   (the snapshot's warm-up start to the end of the calibration window by default), whatever
//!   window the scenario measures. The table is empty in every snapshot so far, so there is no
//!   evidence to say the window matters.
//! - With the yield taken from the snapshot, it is the table's bugs per CPU-hour, where the
//!   table's instructions are billions and a core retires
//!   `ignite_core::score::BILLIONS_PER_CPU_SECOND` billion per second, the rate the gate and tip
//!   costs use. No snapshot has rows yet, so the yield is 0 until one does.

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::protocol::Class;
use ignite_core::score::BILLIONS_PER_CPU_SECOND;

use crate::events::{CommandId, DefectId, Effects, Logged, MachineId, Stage};
use crate::rng::Rng;
use crate::scenario::{MachineState, YieldRate};
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;
use crate::world::{CommandSpec, Verb};

/// Wall seconds of one exploration command.
const SLICE_S: f64 = 600.0;
/// The share of a machine's cores that may be busy once exploration has filled it.
const BUSY_CAP: f64 = 0.7;
/// Upkeep's command IDs start here, far above the world's, so they never collide.
const ID_BASE: u64 = 1 << 62;

/// The exploration half of upkeep.
#[derive(Debug)]
pub struct Exploration {
    /// Each fleet machine's ID.
    machines: Vec<MachineId>,
    snapshot_yield: f64,
    rng: Rng,
    /// Running exploration commands: machine, cores and CPU seconds to earn.
    running: BTreeMap<CommandId, (MachineId, u32, f64)>,
    next_id: u64,
}

impl Exploration {
    pub fn new(snapshot: &Snapshot, fit_to: SimTime, seed: u64) -> Self {
        let machines = snapshot
            .machines
            .iter()
            .enumerate()
            .filter(|(_, m)| m.kind == "fleet")
            .map(|(i, _)| MachineId(i as u32))
            .collect();
        // `explore` rows are whole days, so the day `fit_to` falls in is the first one left out.
        let last_day = fit_to.timestamp().day();
        let fitted: Vec<_> = snapshot
            .explore
            .iter()
            .filter(|r| r.day.as_str() < last_day.as_str())
            .collect();
        let bugs: f64 = fitted.iter().map(|r| f64::from(r.bugs)).sum();
        let billions: f64 = fitted.iter().map(|r| r.instructions).sum();
        let cpu_hours = billions / BILLIONS_PER_CPU_SECOND / 3600.0;
        Exploration {
            machines,
            snapshot_yield: if cpu_hours > 0.0 {
                bugs / cpu_hours
            } else {
                0.0
            },
            rng: Rng::stream(seed, "upkeep.explore"),
            running: BTreeMap::new(),
            next_id: ID_BASE,
        }
    }

    /// Starts a command on each machine with idle cores under the cap, and logs the capacity.
    pub fn pass(&mut self, now: SimTime, state: &State, fx: &mut Effects) {
        let mut available = 0.0;
        let mut explored = 0;
        for &machine in &self.machines {
            let Some(fleet) = state.fleet.get(&machine) else {
                continue;
            };
            if fleet.state == MachineState::Off {
                continue;
            }
            let cap = BUSY_CAP * f64::from(fleet.cores);
            let busy = state.busy_cores.get(&machine).copied().unwrap_or(0.0);
            let own: f64 = self
                .running
                .values()
                .filter(|(m, ..)| *m == machine)
                .map(|(_, cores, _)| f64::from(*cores))
                .sum();
            available += (cap - (busy - own).max(0.0)).max(0.0);
            let headroom = (cap - busy).max(0.0);
            let take = headroom.floor() as u32;
            if take == 0 || self.running.values().any(|(m, ..)| *m == machine) {
                continue;
            }
            let id = CommandId(self.next_id);
            self.next_id += 1;
            let cpu_s = SLICE_S * f64::from(take);
            self.running.insert(id, (machine, take, cpu_s));
            explored += take;
            fx.start(CommandSpec {
                id,
                machine,
                class: Class::Idle,
                urgency: None,
                verb: Verb::Explore,
                family: Some("exploration".to_owned()),
                ticket: None,
                session: None,
                tree: None,
                cores_asked: take,
                cpu_s,
                max_parallel: f64::from(take),
                shrinks: false,
                on_tip_reserve: false,
                resources: Vec::new(),
            });
        }
        fx.log(
            now,
            Logged::IdleCapacity {
                available_cores: available,
                explored_cores: explored,
            },
        );
    }

    /// Records that the ledger stopped command `id` after `cpu_s` CPU seconds, so
    /// [`Exploration::done`] credits that much and not the planned slice.
    pub fn stopped(&mut self, id: CommandId, cpu_s: f64) {
        if let Some(run) = self.running.get_mut(&id) {
            run.2 = cpu_s.min(run.2);
        }
    }

    /// Credits a finished exploration command's CPU time and draws the detections it earned.
    pub fn done(&mut self, now: SimTime, id: CommandId, state: &mut State, fx: &mut Effects) {
        let Some((.., cpu_s)) = self.running.remove(&id) else {
            return;
        };
        let rate = match state.scenario.explore.yield_per_cpu_hour {
            YieldRate::Value(v) => v,
            YieldRate::Snapshot(_) => self.snapshot_yield,
        }
        .clamp(0.0, 1.0);
        if rate <= 0.0 {
            return;
        }
        let chance = 1.0 - (1.0 - rate).powf(cpu_s / 3600.0);
        let escaped: BTreeSet<DefectId> = state
            .staging
            .iter()
            .flat_map(|c| c.defects.iter().copied())
            .filter(|d| !state.fixed_defects.contains(d) && !state.detected_defects.contains(d))
            .collect();
        for defect in escaped {
            if self.rng.chance(chance) {
                state.detected_defects.insert(defect);
                fx.log(
                    now,
                    Logged::DefectDetected {
                        defect,
                        stage: Stage::Explore,
                    },
                );
            }
        }
    }
}
