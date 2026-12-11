//! The simulator's `metrics` part: the measures of a run, computed from its log over the measured
//! window, their spread over seeds, the comparison of two scenarios, and text and JSON reports.
//!
//! Every figure is one entry of [`Metrics`], named `section.name[.key]` with a unit, so that
//! spreading over seeds, paired differences, the text tables and the JSON object are all one
//! loop over the same figures and cannot disagree.
//!
//! Assumptions, each with its evidence:
//!
//! - **The log is the only input.** A ticket is product unless the log shows the run filed it
//!   (`TicketFiled`) or [`Facts::non_product`] lists it; the snapshot's labels were applied by
//!   the extraction (the scenario's `[classify]`), so the caller passes them in `Facts`. A commit
//!   is product when a product ticket's `Landed` row names it; a revert commit never is. The
//!   snapshot has the commit-level rules (subject type, changed paths) only for recorded
//!   tickets, so a run's landings take their ticket's class.
//! - **A redo** is a ticket's work after tip verification reverted its landing (the first
//!   `Reverted` row naming a commit it landed): its claims and its commands from then on count
//!   under `revert-redo`, product ticket or not, since no snapshot ticket is of that kind and the
//!   log's `Released` rows carry no marker for one. The ticket's work still counts toward its
//!   latency as before.
//! - **Landing latency** runs from the earliest start of a `Land`-verb or `land`-class command of
//!   the ticket (the simulated gate's commands are of that class), or from its first `GateEnded`
//!   row when no such command came before (a gate that planned no command), to its `Landed` row, as the delivery patrol's measurement script does with `land` records (`at - wall_s`). The
//!   percentile is the script's: `sorted[min(n - 1, floor(p * n))]`. The script's second kind of
//!   unlanded work (saved and released with no gate) has no log row, so only tickets that began
//!   a gate count as finished and not landed.
//! - **`master` lag** at a moment is the age of the oldest commit on `staging` that `master` does
//!   not yet contain, or zero when there is none; the figure is its mean over the window. A
//!   stall is a stretch in which some commit waited and `master` did not move; after a move
//!   that leaves commits waiting, the next stall starts at that move.
//! - **The master floor.** Each `MasterMoved` carries the instructions of the check runs that
//!   passed before it at the commit it moved to (`billions_before`), which the tip part counts
//!   with listings, builds and build checks left out. Rounds on several machines interleave in
//!   the log, so the commands between two rows cannot say which round they belonged to. A `Tip`
//!   command finishing after a `MasterMoved` and before the next `TipRoundEnded` is a check
//!   *after* the move.
//! - **CPU stages.** `Test` and `Check` verbs are `test`; `Land` is `gate`; `Tip` is `tip_before`
//!   or `tip_after`; `Run` and `Other` (scheduled work every N hours) are `every_n_hours`;
//!   `Search`, `Explore` and `Build` are their own stages.
//! - **Detections** count every defect's first `DefectDetected` row in the window, whether or not
//!   the defect reached `staging`: one a gate caught and the fix loop removed never lands.
//! - **Defects escape** when their commit reached `master` before they were detected, or were
//!   never detected; their hours on `master` run from that move to the defect's fix, its
//!   commit's revert, or the end of the window.
//! - **Worker time** is the time between a ticket's `Claimed` and `Released` rows. Within it, a
//!   command's span is `[started - queued_s, finished]`: waiting on a command. Time after the
//!   ticket's first gate with no command running, while a freeze holds, is waiting on a freeze.
//!   The rest is thinking. Idle time is the integral of `idle` in `WorkerState` rows, each
//!   holding until the next row of its machine.

mod compute;
mod report;
mod stats;

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::events::{LogRow, MachineId, TicketId};
use crate::time::SimTime;

pub use compute::measure_with;
pub use report::{Report, Summary, json, number, text};
pub use stats::{Spread, compare, spread};

/// What the log does not say, which the caller knows from the snapshot and the scenario.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// Tickets of the snapshot that `[classify]` marks as not product work.
    pub non_product: BTreeSet<TicketId>,
    /// The kind of repair work a non-product snapshot ticket is (`master-mover`, `revert-redo`).
    pub repair_kind: BTreeMap<TicketId, String>,
    /// Cores of each machine, for utilization.
    pub machine_cores: BTreeMap<MachineId, f64>,
    /// Test execution a tip round must run before `master` moves, in billions of instructions
    /// (the scenario's `[tip] billions`). Zero accepts every move.
    pub floor_billions: f64,
}

/// One measure of a run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Figure {
    pub unit: String,
    pub value: f64,
}

/// The measures of one run, by `section.name[.key]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Metrics {
    pub figures: BTreeMap<String, Figure>,
}

impl Metrics {
    pub fn get(&self, name: &str) -> Option<f64> {
        self.figures.get(name).map(|f| f.value)
    }

    pub(crate) fn put(&mut self, name: impl Into<String>, value: f64) {
        let name = name.into();
        let unit = unit_of(&name).to_owned();
        self.figures.insert(name, Figure { unit, value });
    }

    /// Whether the run's `master` moves all had the test execution `[tip] billions` asks for.
    pub fn floor_met(&self) -> f64 {
        self.get("master.floor_met").unwrap_or(1.0)
    }
}

/// The unit of a figure, from its name.
fn unit_of(name: &str) -> &'static str {
    let last = name.rsplit('.').next().unwrap_or(name);
    if name.starts_with("workers.") || name.starts_with("cpu.utilization.") || last == "floor_met" {
        return "share";
    }
    if name.starts_with("cpu.core_hours.") || name.starts_with("repair.core_hours.") {
        return "core-hours";
    }
    if name.starts_with("repair.worker_hours.") {
        return "worker-hours";
    }
    if name.starts_with("cpu.queue_wait_hours.") {
        return "hours";
    }
    match name {
        "cpu.idle_core_hours" => "core-hours",
        "latency.product_total_ticket_hours" | "latency.unlanded_ticket_hours" => "ticket-hours",
        "defects.escaped_hours" => "defect-hours",
        n if n.ends_with("_per_day") => "per day",
        n if n.ends_with("_per_hour") => "per hour",
        n if n.ends_with("_hours") => "hours",
        _ => "count",
    }
}

/// Measures the rows of `log` between `from` and `to`, with no facts beyond the log.
pub fn measure(log: &[LogRow], from: SimTime, to: SimTime) -> Metrics {
    measure_with(log, from, to, &Facts::default())
}

#[cfg(test)]
mod tests;
