//! `validate`: the tolerance table of the simulator's design (each figure of a historical replay
//! against what the snapshot recorded over the same window) and the selection fidelity figures.
//!
//! Assumptions, each with its reason:
//!
//! - **A recorded landing** is a claim that ended `landed` in the window; its ticket's class is the
//!   snapshot's `product` flag. It landed when the last `land`-class or `land`-verb command of the
//!   ticket that started before the claim's end finished (when `ignite land` returned), or at the
//!   claim's end when it has none. Its latency runs from the first start of such a command.
//! - **Recorded CPU and queue time** are the `commands` rows that finished (`started + wall_s`)
//!   in the window, by class and by verb, as the simulated figures count commands that finished.
//! - **The recorded `master` lag** at a moment is the age of the oldest tip seen by then that no
//!   tip seen at or after it had been verified by then, since `master` moving to a tip takes in
//!   every older one. Its mean over the window is integrated exactly between the moments a tip
//!   is seen or taken in.
//! - **Recorded freezes** are `emergencies` rows of kind `impose`, the kind upkeep's freeze writes.
//! - **Simulated tip rounds** start at the earliest start, queue included, of a `tip`-class
//!   command that finished on the machine after its previous round ended, and end at its
//!   `TipRoundEnded` row: the log has no row for a round's start.
//! - **Selection fidelity.** The snapshot keeps no list of the checks each gate ran, nor which
//!   Ignite release ran it, so every landing in the window counts and only CPU is compared: a
//!   ticket's `land`-class CPU in history against the run's. Tip rounds are paired in order per
//!   machine, since a run's commits are not history's, and compare the CPU of their checks
//!   (`checks_s`) with the run's `tip`-verb CPU in the round.
//! - **Unpaired figures count against.** A recorded gate whose ticket the run did not land in the
//!   window, and a recorded tip round beyond the run's rounds on its machine, are outside
//!   tolerance: leaving them out would let a run that skips landings or rounds score well.
//!   Simulated landings and rounds the snapshot lacks are not counted, since the share is of
//!   recorded ones.
//! - **Several seeds** are averaged figure by figure; the fidelity figures are the first seed's.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ignite_core::protocol::Class;

use crate::events::{LogRow, Logged, MachineId, TicketId};
use crate::metrics::{self, Metrics, number};
use crate::scenario::{Scenario, ScenarioError, Supply};
use crate::snapshot::Snapshot;
use crate::time::SimTime;
use crate::world::Verb;

const HOUR: f64 = 3600.0;
const DAY: f64 = 86_400.0;

/// How close a simulated figure must be to the recorded one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tolerance {
    /// Within this share of the recorded figure.
    Share(f64),
    /// Within this many, either way.
    Within(f64),
}

impl Tolerance {
    pub fn holds(self, recorded: f64, simulated: f64) -> bool {
        let gap = (simulated - recorded).abs();
        match self {
            Tolerance::Share(share) => gap <= share * recorded.abs() + 1e-9,
            Tolerance::Within(n) => gap <= n + 1e-9,
        }
    }

    fn text(self) -> String {
        match self {
            Tolerance::Share(share) => format!("{}%", number(share * 100.0)),
            Tolerance::Within(n) => format!("±{}", number(n)),
        }
    }
}

/// The rows of the table, in order: name and tolerance.
pub const ROWS: [(&str, Tolerance); 15] = [
    ("tickets landed per day", Tolerance::Share(0.10)),
    ("product tickets landed per day", Tolerance::Share(0.10)),
    ("product landing latency p50 hours", Tolerance::Share(0.25)),
    ("product landing latency p90 hours", Tolerance::Share(0.25)),
    ("core-hours land", Tolerance::Share(0.15)),
    ("core-hours agent", Tolerance::Share(0.15)),
    ("core-hours tip", Tolerance::Share(0.15)),
    ("core-hours idle", Tolerance::Share(0.15)),
    ("tip round median minutes", Tolerance::Share(0.25)),
    ("master lag hours", Tolerance::Share(0.35)),
    ("freezes declared", Tolerance::Within(1.0)),
    ("regressions filed per day", Tolerance::Share(0.30)),
    ("reverts per day", Tolerance::Within(2.0)),
    ("queue wait hours test", Tolerance::Share(0.35)),
    ("queue wait hours land", Tolerance::Share(0.35)),
];

/// The queue-wait rows beyond [`ROWS`]' last, which share its tolerance.
const MORE_QUEUE_VERBS: [&str; 2] = ["check", "tip"];

/// Every row's name and tolerance.
pub fn rows() -> Vec<(String, Tolerance)> {
    let mut out: Vec<(String, Tolerance)> =
        ROWS.iter().map(|(n, t)| ((*n).to_owned(), *t)).collect();
    for verb in MORE_QUEUE_VERBS {
        out.push((format!("queue wait hours {verb}"), Tolerance::Share(0.35)));
    }
    out
}

/// One row of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub recorded: f64,
    pub simulated: f64,
    pub tolerance: Tolerance,
    pub within: bool,
}

/// The table from the two sets of figures.
pub fn table(recorded: &BTreeMap<String, f64>, simulated: &BTreeMap<String, f64>) -> Vec<Row> {
    rows()
        .into_iter()
        .map(|(name, tolerance)| {
            let r = recorded.get(&name).copied().unwrap_or(0.0);
            let s = simulated.get(&name).copied().unwrap_or(0.0);
            Row {
                within: tolerance.holds(r, s),
                name,
                recorded: r,
                simulated: s,
                tolerance,
            }
        })
        .collect()
}

/// `sorted[min(n - 1, floor(p * n))]`, the delivery patrol's percentile; zero for none.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let i = ((p * sorted.len() as f64).floor() as usize).min(sorted.len() - 1);
    sorted[i]
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    percentile(&values, 0.5)
}

/// What the snapshot recorded over `from`..`to`, by row name.
pub fn recorded(snapshot: &Snapshot, from: SimTime, to: SimTime) -> BTreeMap<String, f64> {
    let t = SimTime::from_timestamp;
    let within = |at: SimTime| at >= from && at <= to;
    let days = to.secs_since(from) / DAY;
    let mut out = BTreeMap::new();

    landings(snapshot, from, to, &mut out);
    let mut by_class: BTreeMap<&str, f64> = BTreeMap::new();
    let mut by_verb: BTreeMap<&str, f64> = BTreeMap::new();
    for c in &snapshot.commands {
        let finished = SimTime(t(c.started).0 + (c.wall_s.max(0.0) * 1000.0) as u64);
        if within(finished) {
            *by_class.entry(c.class.as_str()).or_default() += c.cpu_s / HOUR;
            *by_verb.entry(c.verb.as_str()).or_default() += c.queued_s / HOUR;
        }
    }
    for class in ["land", "agent", "tip", "idle"] {
        out.insert(
            format!("core-hours {class}"),
            by_class.get(class).copied().unwrap_or(0.0),
        );
    }
    for verb in ["test", "land", "check", "tip"] {
        out.insert(
            format!("queue wait hours {verb}"),
            by_verb.get(verb).copied().unwrap_or(0.0),
        );
    }

    let rounds: Vec<f64> = snapshot
        .tip_rounds
        .iter()
        .filter(|r| within(t(r.at)))
        .map(|r| r.wall_s / 60.0)
        .collect();
    out.insert("tip round median minutes".into(), median(rounds));
    out.insert("master lag hours".into(), recorded_lag(snapshot, from, to));
    let freezes = snapshot
        .emergencies
        .iter()
        .filter(|e| e.kind == "impose" && within(t(e.at)))
        .count();
    out.insert("freezes declared".into(), freezes as f64);
    let regressions = snapshot
        .regressions
        .iter()
        .filter(|r| r.created.map(t).is_some_and(within))
        .count();
    out.insert(
        "regressions filed per day".into(),
        regressions as f64 / days,
    );
    let reverts = snapshot.reverts.iter().filter(|r| within(t(r.at))).count();
    out.insert("reverts per day".into(), reverts as f64 / days);
    out
}

/// The recorded landings' rows: tickets landed per day, all and product, and the product
/// landing latency's percentiles.
fn landings(snapshot: &Snapshot, from: SimTime, to: SimTime, out: &mut BTreeMap<String, f64>) {
    let t = SimTime::from_timestamp;
    let within = |at: SimTime| at >= from && at <= to;
    let days = to.secs_since(from) / DAY;
    let product: BTreeMap<&str, bool> = snapshot
        .tickets
        .iter()
        .map(|k| (k.id.as_str(), k.product))
        .collect();
    let mut landed: BTreeMap<&str, SimTime> = BTreeMap::new();
    for claim in &snapshot.claims {
        if let Some(ended) = claim
            .ended
            .map(t)
            .filter(|e| claim.how == "landed" && within(*e))
        {
            landed.insert(claim.ticket.as_str(), ended);
        }
    }
    let is_product = |k: &str| product.get(k).copied().unwrap_or(false);
    let landed_product = landed.keys().filter(|k| is_product(k)).count();
    out.insert("tickets landed per day".into(), landed.len() as f64 / days);
    out.insert(
        "product tickets landed per day".into(),
        landed_product as f64 / days,
    );

    let mut first_gate: BTreeMap<&str, SimTime> = BTreeMap::new();
    let mut gate_end: BTreeMap<&str, SimTime> = BTreeMap::new();
    for c in &snapshot.commands {
        let Some(ticket) = c
            .ticket
            .as_deref()
            .filter(|_| c.class == "land" || c.verb == "land")
        else {
            continue;
        };
        let started = t(c.started);
        let e = first_gate.entry(ticket).or_insert(started);
        *e = (*e).min(started);
        if landed.get(ticket).is_some_and(|end| started <= *end) {
            let finished = SimTime(started.0 + (c.wall_s.max(0.0) * 1000.0) as u64);
            let e = gate_end.entry(ticket).or_insert(finished);
            *e = (*e).max(finished);
        }
    }
    let mut latencies: Vec<f64> = landed
        .iter()
        .filter(|(k, _)| is_product(k))
        .filter_map(|(k, end)| {
            let at = gate_end.get(k).copied().unwrap_or(*end);
            first_gate.get(k).map(|g| at.secs_since(*g) / HOUR)
        })
        .collect();
    latencies.sort_by(f64::total_cmp);
    out.insert(
        "product landing latency p50 hours".into(),
        percentile(&latencies, 0.5),
    );
    out.insert(
        "product landing latency p90 hours".into(),
        percentile(&latencies, 0.9),
    );
}

/// The recorded `master` lag, averaged over minutes (see the module's assumptions).
fn recorded_lag(snapshot: &Snapshot, from: SimTime, to: SimTime) -> f64 {
    let mut tips: Vec<(SimTime, Option<SimTime>)> = snapshot
        .tips
        .iter()
        .map(|tip| {
            (
                SimTime::from_timestamp(tip.seen),
                tip.verified.map(SimTime::from_timestamp),
            )
        })
        .collect();
    tips.sort();
    // When each tip was taken in by `master`: the soonest verification of it or a later tip.
    let mut covered = vec![SimTime(u64::MAX); tips.len()];
    let mut soonest = SimTime(u64::MAX);
    for i in (0..tips.len()).rev() {
        if let Some(v) = tips[i].1 {
            soonest = soonest.min(v);
        }
        covered[i] = soonest;
    }
    // Between two moments at which a tip is seen or taken in, the oldest waiting tip is fixed,
    // so the lag grows linearly and its integral is exact.
    let mut moments: Vec<SimTime> = tips
        .iter()
        .map(|(s, _)| *s)
        .chain(covered.iter().copied())
        .filter(|m| *m > from && *m < to)
        .chain([from, to])
        .collect();
    moments.sort();
    moments.dedup();
    let mut sum = 0.0;
    for pair in moments.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let seen = tips.partition_point(|(s, _)| *s <= a);
        let oldest = covered[..seen].partition_point(|c| *c <= a);
        if oldest < seen {
            let s = tips[oldest].0;
            let (x, y) = (a.secs_since(s), b.secs_since(s));
            sum += (y * y - x * x) / 2.0;
        }
    }
    let span = to.secs_since(from);
    if span > 0.0 { sum / span / HOUR } else { 0.0 }
}

/// The run's figures, by row name, from its metrics and log.
pub fn simulated(
    metrics: &Metrics,
    log: &[LogRow],
    from: SimTime,
    to: SimTime,
) -> BTreeMap<String, f64> {
    let days = to.secs_since(from) / DAY;
    let get = |name: &str| metrics.get(name).unwrap_or(0.0);
    let mut out = BTreeMap::new();
    let pairs = [
        (
            "tickets landed per day",
            "throughput.tickets_landed_per_day",
        ),
        (
            "product tickets landed per day",
            "throughput.product_tickets_landed_per_day",
        ),
        (
            "product landing latency p50 hours",
            "latency.product_p50_hours",
        ),
        (
            "product landing latency p90 hours",
            "latency.product_p90_hours",
        ),
        ("master lag hours", "master.lag_hours"),
        ("freezes declared", "master.freezes"),
    ];
    for (row, figure) in pairs {
        out.insert(row.to_owned(), get(figure));
    }
    for class in ["land", "agent", "tip", "idle"] {
        out.insert(
            format!("core-hours {class}"),
            get(&format!("cpu.core_hours.class.{class}")),
        );
    }
    for verb in ["test", "land", "check", "tip"] {
        out.insert(
            format!("queue wait hours {verb}"),
            get(&format!("cpu.queue_wait_hours.{verb}")),
        );
    }
    out.insert(
        "regressions filed per day".into(),
        get("repair.regressions_filed") / days,
    );
    out.insert("reverts per day".into(), get("repair.reverts") / days);
    let rounds = tip_rounds(log, from, to)
        .into_iter()
        .map(|r| r.minutes)
        .collect();
    out.insert("tip round median minutes".into(), median(rounds));
    out
}

/// One simulated tip round.
#[derive(Clone, Debug, PartialEq)]
pub struct SimRound {
    pub machine: MachineId,
    pub minutes: f64,
    /// CPU seconds of its `tip`-verb commands.
    pub checks_s: f64,
}

/// The run's tip rounds that ended in the window, in order.
pub fn tip_rounds(log: &[LogRow], from: SimTime, to: SimTime) -> Vec<SimRound> {
    let mut open: BTreeMap<MachineId, (Option<SimTime>, f64)> = BTreeMap::new();
    let mut out = Vec::new();
    for row in log {
        match &row.what {
            Logged::CommandFinished {
                spec,
                started,
                queued_s,
                cpu_s,
            } if spec.class == Class::Tip => {
                let begun = SimTime(started.0.saturating_sub((queued_s * 1000.0) as u64));
                let entry = open.entry(spec.machine).or_default();
                entry.0 = Some(entry.0.map_or(begun, |b| b.min(begun)));
                if spec.verb == Verb::Tip {
                    entry.1 += cpu_s;
                }
            }
            Logged::TipRoundEnded { machine, .. } => {
                let (begun, checks_s) = open.remove(machine).unwrap_or_default();
                if row.at >= from && row.at <= to {
                    out.push(SimRound {
                        machine: *machine,
                        minutes: begun.map_or(0.0, |b| row.at.secs_since(b) / 60.0),
                        checks_s,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// The selection fidelity lines: the share of landings whose gate CPU is within 30% of the
/// recorded, and the same for tip rounds' check CPU.
pub fn fidelity(snapshot: &Snapshot, log: &[LogRow], from: SimTime, to: SimTime) -> String {
    let within = |at: SimTime| at >= from && at <= to;
    let close = |a: f64, b: f64| (a - b).abs() <= 0.30 * b.abs() + 1e-9;
    let index: BTreeMap<&str, TicketId> = (0u32..)
        .zip(&snapshot.tickets)
        .map(|(i, k)| (k.id.as_str(), TicketId(i)))
        .collect();
    let landed: BTreeSet<&str> = snapshot
        .claims
        .iter()
        .filter(|c| c.how == "landed" && c.ended.map(SimTime::from_timestamp).is_some_and(within))
        .map(|c| c.ticket.as_str())
        .collect();
    let mut recorded_gate: BTreeMap<TicketId, f64> = BTreeMap::new();
    for c in &snapshot.commands {
        let ticket = c.ticket.as_deref().and_then(|k| index.get(k));
        if let Some(ticket) = ticket.filter(|_| c.class == "land") {
            *recorded_gate.entry(*ticket).or_default() += c.cpu_s;
        }
    }
    let mut sim_gate: BTreeMap<TicketId, f64> = BTreeMap::new();
    let mut sim_landed: BTreeSet<TicketId> = BTreeSet::new();
    for row in log {
        match &row.what {
            Logged::CommandFinished { spec, cpu_s, .. } if spec.class == Class::Land => {
                if let Some(ticket) = spec.ticket {
                    *sim_gate.entry(ticket).or_default() += cpu_s;
                }
            }
            Logged::Landed { ticket, .. } if within(row.at) => {
                sim_landed.insert(*ticket);
            }
            _ => {}
        }
    }
    // A recorded landing the run did not make has no gate to compare: it counts as outside.
    let gates: Vec<bool> = landed
        .iter()
        .filter_map(|k| index.get(k))
        .map(|k| {
            sim_landed.contains(k)
                && close(
                    sim_gate.get(k).copied().unwrap_or(0.0),
                    recorded_gate.get(k).copied().unwrap_or(0.0),
                )
        })
        .collect();

    let machines: BTreeMap<&str, MachineId> = (0u32..)
        .zip(&snapshot.machines)
        .map(|(i, m)| (m.name.as_str(), MachineId(i)))
        .collect();
    let mut recorded_rounds: BTreeMap<MachineId, Vec<f64>> = BTreeMap::new();
    let mut rows: Vec<_> = snapshot
        .tip_rounds
        .iter()
        .filter(|r| within(SimTime::from_timestamp(r.at)))
        .collect();
    rows.sort_by_key(|r| (r.at, r.id));
    for r in rows {
        if let Some(m) = machines.get(r.machine.as_str()) {
            recorded_rounds.entry(*m).or_default().push(r.checks_s);
        }
    }
    let mut sim_rounds: BTreeMap<MachineId, Vec<f64>> = BTreeMap::new();
    for r in tip_rounds(log, from, to) {
        sim_rounds.entry(r.machine).or_default().push(r.checks_s);
    }
    let rounds: Vec<bool> = recorded_rounds
        .iter()
        .flat_map(|(m, rec)| {
            let sim = sim_rounds.get(m).cloned().unwrap_or_default();
            // A recorded round the run did not have counts as outside.
            rec.iter()
                .enumerate()
                .map(|(i, r)| sim.get(i).is_some_and(|s| close(*s, *r)))
                .collect::<Vec<_>>()
        })
        .collect();

    let share = |list: &[bool]| {
        if list.is_empty() {
            "no pairs".to_owned()
        } else {
            let n = list.iter().filter(|b| **b).count();
            let pct = 100.0 * n as f64 / list.len() as f64;
            let verdict = if pct >= 80.0 { "ok" } else { "OUT" };
            format!("{n} of {} ({}%) {verdict}", list.len(), number(pct))
        }
    };
    format!(
        "selection fidelity (CPU within 30% for at least 80%):\n  \
         gates of landings     {}\n  tip rounds' checks    {}\n",
        share(&gates),
        share(&rounds)
    )
}

/// The table as text, with a count of the rows out of tolerance.
pub fn text(rows: &[Row], from: SimTime, to: SimTime) -> String {
    let mut out = format!("validation, {} to {}\n", from.pt(), to.pt());
    let _ = writeln!(
        out,
        "{:<36} {:>12} {:>12} {:>10}  ",
        "figure", "recorded", "simulated", "tolerance"
    );
    for row in rows {
        let _ = writeln!(
            out,
            "{:<36} {:>12} {:>12} {:>10}  {}",
            row.name,
            number(row.recorded),
            number(row.simulated),
            row.tolerance.text(),
            if row.within { "ok" } else { "OUT" }
        );
    }
    let out_of = rows.iter().filter(|r| !r.within).count();
    let _ = writeln!(
        out,
        "{} of {} rows within tolerance",
        rows.len() - out_of,
        rows.len()
    );
    out
}

/// Replays `scenario` with historical supply over `seeds` and returns the table, as text with
/// the fidelity lines, and its rows.
pub fn validate(
    snapshot: &Snapshot,
    scenario: &Scenario,
    seeds: &[u64],
) -> Result<(String, Vec<Row>), ScenarioError> {
    let mut scenario = scenario.clone();
    scenario.sim.supply = Supply::Historical;
    let (from, to) = scenario.window()?;
    let facts = super::batch::facts(snapshot, &scenario);
    let mut sums: BTreeMap<String, f64> = BTreeMap::new();
    let mut fidelity_text = String::new();
    for (i, seed) in seeds.iter().enumerate() {
        let outcome = super::run(snapshot, &scenario, *seed)?;
        let m = metrics::measure_with(&outcome.log, from, to, &facts);
        for (name, value) in simulated(&m, &outcome.log, from, to) {
            *sums.entry(name).or_default() += value;
        }
        if i == 0 {
            fidelity_text = fidelity(snapshot, &outcome.log, from, to);
        }
    }
    let n = seeds.len().max(1) as f64;
    let mean: BTreeMap<String, f64> = sums.into_iter().map(|(k, v)| (k, v / n)).collect();
    let rows = table(&recorded(snapshot, from, to), &mean);
    Ok((format!("{}{fidelity_text}", text(&rows, from, to)), rows))
}
