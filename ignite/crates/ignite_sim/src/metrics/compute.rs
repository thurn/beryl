//! Computes a run's [`Metrics`] from its log. See the module header of `metrics` for every
//! modelling choice.

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::protocol::Class;

use super::{Facts, Metrics};
use crate::events::{
    ClaimEnd, CommitId, DefectId, FiledKind, LogRow, Logged, SessionId, Stage, TicketId,
};
use crate::time::SimTime;
use crate::world::{CommandSpec, Verb};

const HOUR: f64 = 3600.0;
const DAY: f64 = 86_400.0;
const CLASSES: [&str; 5] = ["land", "agent", "tip", "batch", "idle"];
const VERBS: [Verb; 9] = [
    Verb::Test,
    Verb::Check,
    Verb::Land,
    Verb::Build,
    Verb::Run,
    Verb::Tip,
    Verb::Search,
    Verb::Explore,
    Verb::Other,
];
const STAGES: [&str; 8] = [
    "test",
    "gate",
    "tip_before",
    "tip_after",
    "every_n_hours",
    "search",
    "explore",
    "build",
];
const DEFECT_STAGES: [Stage; 6] = [
    Stage::Agent,
    Stage::Gate,
    Stage::Recheck,
    Stage::Tip,
    Stage::Post,
    Stage::Explore,
];
const REPAIR_KINDS: [&str; 8] = [
    "regression",
    "flaky",
    "justiciar",
    "freeze-recovery",
    "master-mover",
    "revert-redo",
    "engineering",
    "other",
];

/// A closed span of seconds since the epoch.
type Interval = (f64, f64);

fn secs(t: SimTime) -> f64 {
    t.0 as f64 / 1000.0
}

fn name_of<T: std::fmt::Debug>(value: &T) -> String {
    format!("{value:?}").to_lowercase()
}

/// The total length of the union of `spans` inside `[lo, hi]`.
fn covered(spans: &[Interval], lo: f64, hi: f64) -> f64 {
    merge(spans, lo, hi).iter().map(|(a, b)| b - a).sum()
}

/// The union of `spans`, clipped to `[lo, hi]`, as sorted disjoint intervals.
fn merge(spans: &[Interval], lo: f64, hi: f64) -> Vec<Interval> {
    let mut sorted: Vec<Interval> = spans
        .iter()
        .map(|&(a, b)| (a.max(lo), b.min(hi)))
        .filter(|(a, b)| b > a)
        .collect();
    sorted.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out: Vec<Interval> = Vec::new();
    for (a, b) in sorted {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// The parts of `[lo, hi]` that no span covers.
fn gaps(spans: &[Interval], lo: f64, hi: f64) -> Vec<Interval> {
    let mut out = Vec::new();
    let mut at = lo;
    for (a, b) in merge(spans, lo, hi) {
        if a > at {
            out.push((at, a));
        }
        at = b;
    }
    if hi > at {
        out.push((at, hi));
    }
    out
}

/// The `p`-th percentile of ascending `sorted` as the delivery patrol's measurement script takes it.
fn script_percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((p * sorted.len() as f64) as usize).min(sorted.len() - 1)]
}

fn stage_of(spec: &CommandSpec, after_master: bool) -> &'static str {
    match spec.verb {
        Verb::Test | Verb::Check => "test",
        Verb::Land => "gate",
        Verb::Tip if after_master => "tip_after",
        Verb::Tip => "tip_before",
        Verb::Run | Verb::Other => "every_n_hours",
        Verb::Search => "search",
        Verb::Explore => "explore",
        Verb::Build => "build",
    }
}

fn filed_name(kind: FiledKind) -> &'static str {
    match kind {
        FiledKind::Regression => "regression",
        FiledKind::Flaky => "flaky",
        FiledKind::Justiciar => "justiciar",
        FiledKind::MasterMover => "master-mover",
        // The emergency upkeep declares is the landings freeze; its ticket is the recovery.
        FiledKind::Emergency => "freeze-recovery",
        FiledKind::Exploration => "exploration",
        FiledKind::CheckEngineering => "engineering",
    }
}

struct Defect {
    commit: CommitId,
    detected: Option<(SimTime, Stage)>,
    fixed: Option<SimTime>,
}

// One pass over the log keeps every measure on the same ordered rows; the passes share the
// ticket, commit and master state, so splitting them would only move that state into a struct.
#[expect(clippy::too_many_lines)]
/// Measures the rows of `log` with the measured window `[from, to]`.
pub fn measure_with(log: &[LogRow], from: SimTime, to: SimTime, facts: &Facts) -> Metrics {
    let rows: Vec<&LogRow> = {
        let mut rows: Vec<&LogRow> = log.iter().filter(|r| r.at <= to).collect();
        rows.sort_by_key(|r| r.at);
        rows
    };
    let (lo, hi) = (secs(from), secs(to));
    let window = (hi - lo).max(1e-9);
    let clip = |a: f64, b: f64| (b.min(hi) - a.max(lo)).max(0.0);
    let in_window = |t: SimTime| t >= from && t <= to;

    // Who is product: every ticket the log does not show the run filing and the facts do not list.
    let filed: BTreeMap<TicketId, FiledKind> = rows
        .iter()
        .filter_map(|r| match &r.what {
            Logged::TicketFiled { ticket, kind } => Some((*ticket, *kind)),
            _ => None,
        })
        .collect();
    let product = |t: TicketId| !filed.contains_key(&t) && !facts.non_product.contains(&t);
    let kind_of = |t: TicketId| -> String {
        filed.get(&t).map_or_else(
            || {
                facts
                    .repair_kind
                    .get(&t)
                    .cloned()
                    .unwrap_or_else(|| "other".to_owned())
            },
            |k| filed_name(*k).to_owned(),
        )
    };

    let mut m = Metrics::default();
    let mut landed_commit: BTreeMap<CommitId, (TicketId, SimTime)> = BTreeMap::new();
    let mut first_gate: BTreeMap<TicketId, SimTime> = BTreeMap::new();
    let mut landed_at: BTreeMap<TicketId, SimTime> = BTreeMap::new();
    let mut closed: BTreeSet<TicketId> = BTreeSet::new();
    let mut pending: BTreeMap<CommitId, SimTime> = BTreeMap::new();
    let mut promoted_at: BTreeMap<CommitId, SimTime> = BTreeMap::new();
    let mut reverted_at: BTreeMap<CommitId, SimTime> = BTreeMap::new();
    let mut defects: BTreeMap<DefectId, Defect> = BTreeMap::new();
    // The first detection of every defect, including one caught at a gate that never landed.
    let mut first_detected: BTreeMap<DefectId, (SimTime, Stage)> = BTreeMap::new();

    // Master: lag integral (second squared), stalls, freezes, floor.
    let mut cursor = from;
    let mut lag_integral = 0.0;
    let mut stall_start: Option<SimTime> = None;
    let mut longest_stall = 0.0_f64;
    let mut freeze_start: Option<SimTime> = None;
    let mut freeze_spans: Vec<Interval> = Vec::new();
    let mut moves = 0.0;
    let mut moves_ok = 0.0;
    let mut after_master = false;
    // Tickets, not landings: a ticket landed again after a revert counts once.
    let mut master_tickets: BTreeSet<TicketId> = BTreeSet::new();
    let mut master_commits = 0.0;
    let mut landed_product: BTreeSet<TicketId> = BTreeSet::new();
    let mut landed_all: BTreeSet<TicketId> = BTreeSet::new();

    // CPU and workers.
    let mut cpu_class: BTreeMap<String, f64> =
        CLASSES.iter().map(|c| (c.to_string(), 0.0)).collect();
    let mut cpu_verb: BTreeMap<String, f64> = VERBS.iter().map(|v| (name_of(v), 0.0)).collect();
    let mut cpu_stage: BTreeMap<String, f64> =
        STAGES.iter().map(|s| (s.to_string(), 0.0)).collect();
    let mut queue_wait: BTreeMap<String, f64> = VERBS.iter().map(|v| (name_of(v), 0.0)).collect();
    let mut machine_busy: BTreeMap<u32, f64> = BTreeMap::new();
    let mut repair_core: BTreeMap<String, f64> =
        REPAIR_KINDS.iter().map(|k| (k.to_string(), 0.0)).collect();
    // When each ticket's landing was first reverted: its work after that is a `revert-redo`.
    let mut redo_since: BTreeMap<TicketId, f64> = BTreeMap::new();
    let mut idle_core_hours = 0.0;
    let mut regressions = 0.0;
    let mut reverts = 0.0;
    let mut command_spans: BTreeMap<TicketId, Vec<Interval>> = BTreeMap::new();
    let mut open_claims: BTreeMap<SessionId, (TicketId, f64)> = BTreeMap::new();
    let mut claims: Vec<(TicketId, f64, f64)> = Vec::new();
    let mut worker_samples: BTreeMap<u32, (f64, f64)> = BTreeMap::new(); // machine -> (since, idle)
    let mut idle_worker_s = 0.0;
    let mut introduced = 0.0;

    // Adds the lag over `[cursor, t]`, given the oldest commit waiting.
    macro_rules! advance {
        ($t:expr) => {{
            let t: SimTime = $t;
            let (a, b) = (secs(cursor).max(lo), secs(t).min(hi));
            if b > a {
                if let Some(oldest) = pending.values().map(|t| secs(*t)).reduce(f64::min) {
                    lag_integral += ((b - oldest).powi(2) - (a - oldest).powi(2)) / 2.0;
                }
            }
            cursor = cursor.max(t);
        }};
    }
    macro_rules! close_stall {
        ($t:expr) => {{
            if let Some(start) = stall_start.take() {
                longest_stall = longest_stall.max(clip(secs(start), secs($t)));
            }
        }};
    }

    for row in &rows {
        let t = row.at;
        advance!(t);
        match &row.what {
            Logged::CommandFinished {
                spec,
                started,
                queued_s,
                cpu_s,
            } => {
                let begun = secs(*started);
                if let Some(ticket) = spec.ticket {
                    command_spans
                        .entry(ticket)
                        .or_default()
                        .push((begun - queued_s, secs(t)));
                    if spec.verb == Verb::Land || spec.class == Class::Land {
                        let e = first_gate.entry(ticket).or_insert(*started);
                        *e = (*e).min(*started);
                    }
                }
                let stage = stage_of(spec, after_master);
                if !in_window(t) {
                    continue;
                }
                let hours = cpu_s / HOUR;
                *cpu_class.entry(name_of(&spec.class)).or_default() += hours;
                *cpu_verb.entry(name_of(&spec.verb)).or_default() += hours;
                *cpu_stage.entry(stage.to_owned()).or_default() += hours;
                *queue_wait.entry(name_of(&spec.verb)).or_default() += queued_s / HOUR;
                *machine_busy.entry(spec.machine.0).or_default() += cpu_s;
                if let Some(ticket) = spec.ticket {
                    if redo_since
                        .get(&ticket)
                        .is_some_and(|since| secs(t) >= *since)
                    {
                        *repair_core.entry("revert-redo".to_owned()).or_default() += hours;
                    } else if !product(ticket) {
                        *repair_core.entry(kind_of(ticket)).or_default() += hours;
                    }
                }
            }
            Logged::Claimed {
                ticket, session, ..
            } => {
                open_claims.insert(*session, (*ticket, secs(t)));
            }
            Logged::Released {
                ticket,
                session,
                how,
            } => {
                if let Some((_, start)) = open_claims.remove(session) {
                    claims.push((*ticket, start, secs(t)));
                }
                if *how == ClaimEnd::Closed {
                    closed.insert(*ticket);
                }
            }
            Logged::Landed { ticket, commit } => {
                landed_commit.insert(*commit, (*ticket, t));
                landed_at.entry(*ticket).or_insert(t);
                pending.insert(*commit, t);
                stall_start.get_or_insert(t);
                if in_window(t) {
                    landed_all.insert(*ticket);
                    if product(*ticket) {
                        landed_product.insert(*ticket);
                    }
                }
            }
            Logged::MasterMoved {
                commit,
                billions_before,
                ..
            } => {
                let reached: Vec<CommitId> = pending.range(..=*commit).map(|(c, _)| *c).collect();
                for c in &reached {
                    pending.remove(c);
                    promoted_at.insert(*c, t);
                    if in_window(t)
                        && let Some((k, _)) = landed_commit.get(c).filter(|(k, _)| product(*k))
                    {
                        master_tickets.insert(*k);
                        master_commits += 1.0;
                    }
                }
                close_stall!(t);
                if !pending.is_empty() {
                    stall_start = Some(t);
                }
                if in_window(t) {
                    moves += 1.0;
                    moves_ok += f64::from(u8::from(*billions_before >= facts.floor_billions));
                }
                after_master = true;
            }
            Logged::TipRoundEnded { .. } => {
                after_master = false;
            }
            Logged::RegressionFiled { .. } => regressions += f64::from(u8::from(in_window(t))),
            Logged::Reverted { culprit, revert } => {
                if let Some((ticket, _)) = landed_commit.get(culprit) {
                    // The ticket's claims from now on are its redo.
                    redo_since.entry(*ticket).or_insert(secs(t));
                }
                reverted_at.insert(*culprit, t);
                pending.insert(*revert, t);
                stall_start.get_or_insert(t);
                reverts += f64::from(u8::from(in_window(t)));
            }
            Logged::DefectIntroduced { defect, commit } => {
                defects.insert(
                    *defect,
                    Defect {
                        commit: *commit,
                        detected: first_detected.get(defect).copied(),
                        fixed: None,
                    },
                );
                introduced += f64::from(u8::from(in_window(t)));
            }
            Logged::DefectDetected { defect, stage } => {
                first_detected.entry(*defect).or_insert((t, *stage));
                if let Some(d) = defects.get_mut(defect) {
                    d.detected.get_or_insert((t, *stage));
                }
            }
            Logged::DefectFixed { defect } => {
                if let Some(d) = defects.get_mut(defect) {
                    d.fixed.get_or_insert(t);
                }
            }
            Logged::FreezeStarted => {
                freeze_start.get_or_insert(t);
            }
            Logged::FreezeEnded => {
                if let Some(start) = freeze_start.take() {
                    freeze_spans.push((secs(start), secs(t)));
                }
            }
            Logged::IdleCapacity {
                available_cores, ..
            } => {
                if in_window(t) {
                    idle_core_hours += available_cores * 60.0 / HOUR;
                }
            }
            Logged::WorkerState { machine, idle, .. } => {
                if let Some((since, count)) =
                    worker_samples.insert(machine.0, (secs(t), f64::from(*idle)))
                {
                    idle_worker_s += count * clip(since, secs(t));
                }
            }
            Logged::GateEnded { ticket, .. } => {
                first_gate.entry(*ticket).or_insert(t);
            }
            Logged::GreenMoved { .. } | Logged::TicketFiled { .. } => {}
        }
    }
    #[allow(unused_assignments)]
    {
        advance!(to);
    }
    close_stall!(to);
    if let Some(start) = freeze_start {
        freeze_spans.push((secs(start), hi));
    }
    for (since, count) in worker_samples.values() {
        idle_worker_s += count * clip(*since, hi);
    }
    for (_, (ticket, start)) in open_claims {
        claims.push((ticket, start, hi));
    }

    // Throughput.
    m.put(
        "throughput.product_tickets_master_per_day",
        master_tickets.len() as f64 * DAY / window,
    );
    m.put(
        "throughput.product_tickets_landed_per_day",
        landed_product.len() as f64 * DAY / window,
    );
    m.put(
        "throughput.product_commits_promoted_per_hour",
        master_commits * HOUR / window,
    );
    m.put(
        "throughput.tickets_landed_per_day",
        landed_all.len() as f64 * DAY / window,
    );

    // Landing latency.
    let mut latencies: Vec<f64> = landed_at
        .iter()
        .filter(|(k, at)| product(**k) && in_window(**at))
        .filter_map(|(k, at)| first_gate.get(k).map(|g| at.secs_since(*g) / HOUR))
        .collect();
    latencies.sort_by(f64::total_cmp);
    let unlanded: Vec<f64> = first_gate
        .iter()
        .filter(|(k, g)| {
            product(**k) && **g <= to && !landed_at.contains_key(k) && !closed.contains(k)
        })
        .map(|(_, g)| to.secs_since(*g) / HOUR)
        .collect();
    m.put(
        "latency.product_p50_hours",
        script_percentile(&latencies, 0.5),
    );
    m.put(
        "latency.product_p90_hours",
        script_percentile(&latencies, 0.9),
    );
    m.put("latency.product_total_ticket_hours", latencies.iter().sum());
    m.put("latency.unlanded_tickets", unlanded.len() as f64);
    m.put("latency.unlanded_ticket_hours", unlanded.iter().sum());

    // Master.
    m.put("master.lag_hours", lag_integral / window / HOUR);
    m.put("master.longest_stall_hours", longest_stall / HOUR);
    m.put("master.frozen_hours", covered(&freeze_spans, lo, hi) / HOUR);
    let freezes = rows
        .iter()
        .filter(|r| in_window(r.at) && r.what == Logged::FreezeStarted)
        .count();
    m.put("master.freezes", freezes as f64);
    m.put("master.moves", moves);
    m.put(
        "master.floor_met",
        if moves > 0.0 { moves_ok / moves } else { 1.0 },
    );

    // Defects.
    let mut detected: BTreeMap<Stage, f64> = DEFECT_STAGES.iter().map(|s| (*s, 0.0)).collect();
    let mut escaped = 0.0;
    let mut escaped_s = 0.0;
    let mut undetected = 0.0;
    for (at, stage) in first_detected.values() {
        if in_window(*at) {
            *detected.entry(*stage).or_default() += 1.0;
        }
    }
    for d in defects.values() {
        if d.detected.is_none() && d.fixed.is_none() {
            undetected += 1.0;
        }
        let is_product = landed_commit
            .get(&d.commit)
            .is_some_and(|(k, _)| product(*k));
        let Some(on_master) = promoted_at.get(&d.commit).copied().filter(|_| is_product) else {
            continue;
        };
        let found_first = d
            .detected
            .is_some_and(|(at, stage)| stage != Stage::Post && at <= on_master);
        if found_first || on_master > to {
            continue;
        }
        let end = [d.fixed, reverted_at.get(&d.commit).copied()]
            .into_iter()
            .flatten()
            .min()
            .map_or(hi, |t| secs(t).min(hi));
        let span = clip(secs(on_master), end);
        if span > 0.0 || in_window(on_master) {
            escaped += 1.0;
            escaped_s += span;
        }
    }
    m.put("defects.introduced", introduced);
    for (stage, n) in detected {
        m.put(format!("defects.detected.{}", name_of(&stage)), n);
    }
    m.put("defects.escaped", escaped);
    m.put("defects.escaped_hours", escaped_s / HOUR);
    m.put("defects.undetected_at_end", undetected);

    // Repair and workers: split each claim into command, freeze and thinking time.
    let mut worker_hours: BTreeMap<String, f64> =
        REPAIR_KINDS.iter().map(|k| (k.to_string(), 0.0)).collect();
    let (mut thinking, mut waiting_cmd, mut waiting_freeze) = (0.0, 0.0, 0.0);
    for (ticket, start, end) in &claims {
        let (a, b) = (start.max(lo), end.min(hi));
        if b <= a {
            continue;
        }
        let spans = command_spans
            .get(ticket)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let on_commands = covered(spans, a, b);
        let free = gaps(spans, a, b);
        let gate = first_gate.get(ticket).map_or(f64::INFINITY, |g| secs(*g));
        let frozen: f64 = free
            .iter()
            .map(|&(x, y)| covered(&freeze_spans, x.max(gate), y))
            .sum();
        waiting_cmd += on_commands;
        waiting_freeze += frozen;
        thinking += (b - a) - on_commands - frozen;
        if redo_since.get(ticket).is_some_and(|since| *start >= *since) {
            *worker_hours.entry("revert-redo".to_owned()).or_default() += (b - a) / HOUR;
        } else if !product(*ticket) {
            *worker_hours.entry(kind_of(*ticket)).or_default() += (b - a) / HOUR;
        }
    }
    let busy_total = thinking + waiting_cmd + waiting_freeze + idle_worker_s;
    let share = |x: f64| {
        if busy_total > 0.0 {
            x / busy_total
        } else {
            0.0
        }
    };
    m.put("workers.thinking_share", share(thinking));
    m.put("workers.waiting_command_share", share(waiting_cmd));
    m.put("workers.waiting_freeze_share", share(waiting_freeze));
    m.put("workers.idle_share", share(idle_worker_s));
    for kind in worker_hours
        .keys()
        .chain(repair_core.keys())
        .collect::<BTreeSet<_>>()
    {
        m.put(
            format!("repair.worker_hours.{kind}"),
            worker_hours.get(kind).copied().unwrap_or(0.0),
        );
        m.put(
            format!("repair.core_hours.{kind}"),
            repair_core.get(kind).copied().unwrap_or(0.0),
        );
    }
    m.put("repair.regressions_filed", regressions);
    m.put("repair.reverts", reverts);

    // CPU.
    for (k, v) in cpu_class {
        m.put(format!("cpu.core_hours.class.{k}"), v);
    }
    for (k, v) in cpu_verb {
        m.put(format!("cpu.core_hours.verb.{k}"), v);
    }
    for (k, v) in cpu_stage {
        m.put(format!("cpu.core_hours.stage.{k}"), v);
    }
    for (machine, cores) in &facts.machine_cores {
        let busy = machine_busy.get(&machine.0).copied().unwrap_or(0.0);
        m.put(
            format!("cpu.utilization.machine{}", machine.0),
            busy / (cores * window),
        );
    }
    m.put("cpu.idle_core_hours", idle_core_hours);
    for (k, v) in queue_wait {
        m.put(format!("cpu.queue_wait_hours.{k}"), v);
    }
    m
}
