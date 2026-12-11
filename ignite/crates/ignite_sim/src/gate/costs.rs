//! What a gate's commands cost, from the gates the snapshot recorded.
//!
//! Assumptions:
//!
//! - **Fit window.** Only commands that started before `sim.fit_to` are read (the snapshot's
//!   warm-up start to the end of the calibration window by default), whatever window the scenario
//!   measures, so held-out gates never set a cost. Evidence: a family's start-up and core use are
//!   medians over hundreds of commands, which the held-out days do not move.
//! - **A recorded gate command** is a command of class `land` with a family. The snapshot keeps
//!   one row per command, not the number of checks it ran, so a family's cost per check cannot be
//!   read from it. A check batch is costed from the check book's median costs instead (see
//!   `gate/mod.rs`), and the recorded commands of all gates give only what the book does not:
//!   the family's start-up and how many cores its commands used. A gate whose own recorded
//!   commands the request carries is ratio-adjusted from them by [`adjust`]. One gate (one run of `ignite land` or
//!   `ignite check`) is several such rows, one per family command; the agents part's traces
//!   group them back into one gate (`agents/trace.rs`).
//! - **Start-up and listing.** A family's listing command costs the *smallest* CPU time any
//!   recorded gate command of the family took, the command that ran the fewest checks. The
//!   median is kept for [`GateCosts::family`] to report. With no record the listing costs nothing
//!   and is not started.
//! - **Cores.** A family's commands use the median of `cpu_s / wall_s` over its recorded gate
//!   commands, at least one core and at most [`MAX_PARALLEL`]. With no record, one core.
//! - **Express commands** are the recorded `land`-class commands with no family (the express
//!   lane's own commands, which the daemon records without one). Their median CPU time is the cost
//!   of one express landing; with none recorded an express landing costs nothing.

use std::collections::BTreeMap;

use ignite_core::admission::median;

use crate::builds::adjust_recorded;
use crate::snapshot::{Command, Snapshot};
use crate::time::SimTime;

/// The most cores one gate command is assumed to use.
pub const MAX_PARALLEL: f64 = 64.0;

/// What the recorded gate commands of one family say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FamilyCost {
    pub median_cpu_s: f64,
    pub min_cpu_s: f64,
    pub parallel: f64,
}

/// The recorded costs of every family's gate commands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GateCosts {
    families: BTreeMap<String, FamilyCost>,
    express: Option<FamilyCost>,
}

impl GateCosts {
    pub fn from_snapshot(snapshot: &Snapshot, fit_to: SimTime) -> Self {
        let mut by_family: BTreeMap<Option<&str>, Vec<(f64, f64)>> = BTreeMap::new();
        let fitted = |c: &&Command| SimTime::from_timestamp(c.started) < fit_to;
        for c in snapshot
            .commands
            .iter()
            .filter(|c| c.class == "land")
            .filter(fitted)
        {
            by_family
                .entry(c.family.as_deref())
                .or_default()
                .push((c.cpu_s, c.wall_s));
        }
        let summarize = |rows: &[(f64, f64)]| {
            let cpu: Vec<f64> = rows.iter().map(|r| r.0).collect();
            let cores: Vec<f64> = rows
                .iter()
                .filter(|r| r.1 > 0.0)
                .map(|r| r.0 / r.1)
                .collect();
            FamilyCost {
                median_cpu_s: median(&cpu).unwrap_or(0.0),
                min_cpu_s: cpu
                    .iter()
                    .copied()
                    .fold(f64::INFINITY, f64::min)
                    .min(f64::MAX),
                parallel: median(&cores).unwrap_or(1.0).clamp(1.0, MAX_PARALLEL),
            }
        };
        let mut costs = GateCosts::default();
        for (family, rows) in by_family {
            match family {
                Some(name) => {
                    costs.families.insert(name.to_owned(), summarize(&rows));
                }
                None => costs.express = Some(summarize(&rows)),
            }
        }
        costs
    }

    /// Costs written by hand, for tests.
    pub fn with(families: &[(&str, FamilyCost)], express: Option<FamilyCost>) -> Self {
        GateCosts {
            families: families
                .iter()
                .map(|(name, cost)| ((*name).to_owned(), *cost))
                .collect(),
            express,
        }
    }

    /// `family`'s recorded costs; zero start-up and one core for an unknown family.
    pub fn family(&self, family: &str) -> FamilyCost {
        self.families.get(family).copied().unwrap_or(FamilyCost {
            median_cpu_s: 0.0,
            min_cpu_s: 0.0,
            parallel: 1.0,
        })
    }

    /// One express landing's cost, when any was recorded.
    pub fn express(&self) -> Option<FamilyCost> {
        self.express
    }
}

/// A recorded gate family's CPU seconds under the scenario: `recorded` times the ratio of the
/// family's modelled cost under the scenario to its modelled cost under history's model, or the
/// scenario's modelled cost when history's model gives it none.
pub fn adjust(recorded_cpu_s: f64, scenario_billions: f64, history_billions: f64) -> f64 {
    adjust_recorded(recorded_cpu_s, scenario_billions, history_billions)
}
