//! Traces: a claim's recorded commands cut into segments, and the library of recorded fix loops.
//!
//! Assumptions, each with its evidence or the reason none exists:
//!
//! - **A claim's commands** are the snapshot's commands with the claim's session and ticket that
//!   started between the claim and its end, in order of start (then of id).
//! - **Think time** is the gap between one command's end (`started + wall_s`) and the next one's
//!   start, the gap from the claim to its first command, and the gap from the last command's end
//!   to the claim's end. Commands that overlap leave no gap.
//! - **A gate** is one run of `ignite land` or `ignite check`. Its rows are the commands of class
//!   `land` or verb `land` (the rule the defects part uses for history). The daemon records one
//!   row per family command of a gate, as `gate/costs.rs` reads them, so consecutive such rows of
//!   a claim are one gate when no other command started between them and each started no more
//!   than [`GATE_JOIN`] after the gate's rows so far ended: a gate's listings and builds run at
//!   once and its check batches start when they end, while a fix loop between two gates takes
//!   minutes. A gate lands when it passes if any of its rows has verb `land`; any other gate is
//!   an `ignite check` gate. Its failures are those of all its rows.
//! - **A rebase conflict** is a gate with a row whose outcome is `conflict`. The snapshot holds no exit
//!   codes, so the outcome text is the only sign of one; a snapshot that never writes it models
//!   no conflicts. A conflict's gate command and the work after it until the next gate replay
//!   as recorded: no scenario changes whether a rebase conflicts.
//! - **A gate's failures** are the families of its non-flaky failures. A failure whose rerun
//!   passed (`failures.flaky`) is a flake the gate absorbed and starts no fix loop.
//! - **A command with almost no CPU** (under a thousandth of its wall time) waited on something
//!   other than cores, the hub or a person, so it replays as think time of its wall time.
//! - **A claim that landed with no `land` gate in its commands** (the snapshot lost the record)
//!   gets a `land` gate with no recorded commands at its end, so that it lands.
//! - **Fix loops by family.** A loop is drawn from the recorded loops whose gate failed in the
//!   same family, or from every recorded loop when the family has fewer than five
//!   ([`MIN_FAMILY_LOOPS`]). With no recorded loop at all, a loop is [`DEFAULT_LOOP`] of think
//!   time: there is no evidence to draw from, and a fix of a single failure taking a worker
//!   twenty minutes is the order of the loops the design discussion quoted.

use std::collections::{BTreeMap, VecDeque};

use ignite_core::protocol::Class;

use crate::events::ClaimEnd;
use crate::rng::Rng;
use crate::snapshot::{Claim, Command, Snapshot};
use crate::time::{SimTime, Span};
use crate::world::Verb;

/// Families with fewer recorded loops than this draw from every family's loops.
pub const MIN_FAMILY_LOOPS: usize = 5;

/// The longest pause between the rows of one recorded gate.
pub const GATE_JOIN: Span = Span::seconds(10);

/// The loop of a family when no loop was recorded at all.
pub const DEFAULT_LOOP: Span = Span::minutes(20);

/// One recorded command as a worker replays it.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedCommand {
    pub verb: Verb,
    pub class: Class,
    pub family: Option<String>,
    pub cpu_s: f64,
    pub wall_s: f64,
}

impl RecordedCommand {
    fn from_row(row: &Command) -> Self {
        RecordedCommand {
            verb: parse_verb(&row.verb),
            class: parse_class(&row.class),
            family: row.family.clone(),
            cpu_s: row.cpu_s.max(0.0),
            wall_s: row.wall_s.max(0.0),
        }
    }

    /// The most cores it used at once: its CPU over its wall time, at least a hundredth.
    pub fn parallel(&self) -> f64 {
        if self.wall_s > 0.0 {
            (self.cpu_s / self.wall_s).max(0.01)
        } else {
            1.0
        }
    }
}

/// One step of a segment.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Think(Span),
    Run(RecordedCommand),
}

/// A recorded gate.
#[derive(Clone, Debug, PartialEq)]
pub struct GateStep {
    /// An `ignite land` gate, whose pass lands the ticket.
    pub land: bool,
    pub commands: Vec<RecordedCommand>,
    /// The families of its non-flaky failures in history.
    pub failed: Vec<String>,
}

/// A part of a claim's trace.
#[derive(Clone, Debug, PartialEq)]
pub enum Segment {
    /// Think and commands before the first gate, or after a gate that passed.
    Work(Vec<Step>),
    Gate(GateStep),
    /// From a failed gate to the next gate, tagged with the gate's failed families.
    FixLoop {
        families: Vec<String>,
        steps: Vec<Step>,
    },
    /// From a `land` that ended in a rebase conflict to the next gate, the conflicting command
    /// first.
    Conflict(Vec<Step>),
    End(ClaimEnd),
}

/// A claim's segments, in order; the last is always [`Segment::End`].
pub type Trace = VecDeque<Segment>;

pub fn parse_verb(text: &str) -> Verb {
    match text {
        "test" => Verb::Test,
        "check" => Verb::Check,
        "land" => Verb::Land,
        "build" => Verb::Build,
        "run" => Verb::Run,
        "tip" => Verb::Tip,
        "search" => Verb::Search,
        "explore" => Verb::Explore,
        _ => Verb::Other,
    }
}

pub fn parse_class(text: &str) -> Class {
    Class::ALL
        .into_iter()
        .find(|c| c.as_str() == text)
        .unwrap_or(Class::Agent)
}

pub fn parse_end(text: &str) -> ClaimEnd {
    match text {
        "landed" => ClaimEnd::Landed,
        "closed" => ClaimEnd::Closed,
        "stopped" => ClaimEnd::Stopped,
        _ => ClaimEnd::Released,
    }
}

fn is_gate(row: &Command) -> bool {
    row.class == "land" || row.verb == "land"
}

/// The commands of each command id that failed, by family, leaving out flakes.
pub fn failed_families(snapshot: &Snapshot) -> BTreeMap<i64, Vec<String>> {
    let mut out: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for f in snapshot.failures.iter().filter(|f| !f.flaky) {
        let list = out.entry(f.command).or_default();
        if !list.contains(&f.family) {
            list.push(f.family.clone());
        }
    }
    out
}

/// Cuts `claim`'s commands into its trace.
pub fn cut(claim: &Claim, snapshot: &Snapshot, failed: &BTreeMap<i64, Vec<String>>) -> Trace {
    let claimed = SimTime::from_timestamp(claim.claimed);
    let ended = claim.ended.map(SimTime::from_timestamp);
    let mut rows: Vec<&Command> = snapshot
        .commands
        .iter()
        .filter(|c| {
            c.session.as_deref() == Some(claim.session.as_str())
                && c.ticket.as_deref() == Some(claim.ticket.as_str())
        })
        .filter(|c| {
            let at = SimTime::from_timestamp(c.started);
            at >= claimed && ended.is_none_or(|e| at <= e)
        })
        .collect();
    rows.sort_by_key(|c| (SimTime::from_timestamp(c.started), c.id));

    let mut trace = Trace::new();
    let mut current = Segment::Work(Vec::new());
    let mut cursor = claimed;
    for item in group(&rows) {
        let first = item[0];
        let started = SimTime::from_timestamp(first.started);
        steps_of(&mut current).push(Step::Think(started - cursor));
        let commands: Vec<RecordedCommand> =
            item.iter().map(|r| RecordedCommand::from_row(r)).collect();
        if !is_gate(first) {
            let command = commands.into_iter().next().expect("one row");
            if command.cpu_s < command.wall_s * 1e-3 {
                steps_of(&mut current).push(Step::Think(Span::from_secs_f64(command.wall_s)));
            } else {
                steps_of(&mut current).push(Step::Run(command));
            }
        } else if item
            .iter()
            .any(|r| r.outcome.as_deref() == Some("conflict"))
        {
            trace.push_back(std::mem::replace(
                &mut current,
                Segment::Conflict(Vec::new()),
            ));
            steps_of(&mut current).extend(commands.into_iter().map(Step::Run));
        } else {
            let mut failures: Vec<String> = Vec::new();
            for row in &item {
                for family in failed.get(&row.id).into_iter().flatten() {
                    if !failures.contains(family) {
                        failures.push(family.clone());
                    }
                }
            }
            trace.push_back(std::mem::replace(
                &mut current,
                if failures.is_empty() {
                    Segment::Work(Vec::new())
                } else {
                    Segment::FixLoop {
                        families: failures.clone(),
                        steps: Vec::new(),
                    }
                },
            ));
            trace.push_back(Segment::Gate(GateStep {
                land: item.iter().any(|r| r.verb == "land"),
                commands,
                failed: failures,
            }));
        }
        cursor = cursor.max(end_of(&item));
    }
    if let Some(ended) = ended {
        steps_of(&mut current).push(Step::Think(ended - cursor));
    }
    trace.push_back(current);
    let how = parse_end(&claim.how);
    let landed_gate = trace
        .iter()
        .any(|s| matches!(s, Segment::Gate(g) if g.land));
    if how == ClaimEnd::Landed && !landed_gate {
        trace.push_back(Segment::Gate(GateStep {
            land: true,
            commands: Vec::new(),
            failed: Vec::new(),
        }));
    }
    trace.retain(|s| !matches!(s, Segment::Work(steps) if steps.is_empty()));
    trace.push_back(Segment::End(how));
    trace
}

fn end_of(rows: &[&Command]) -> SimTime {
    rows.iter()
        .map(|r| SimTime::from_timestamp(r.started) + Span::from_secs_f64(r.wall_s.max(0.0)))
        .max()
        .unwrap_or_default()
}

/// `rows`, in order, as single commands and recorded gates: each gate's rows together.
fn group<'a>(rows: &[&'a Command]) -> Vec<Vec<&'a Command>> {
    let mut items: Vec<Vec<&Command>> = Vec::new();
    for &row in rows {
        let joins = is_gate(row)
            && items.last().is_some_and(|last| {
                is_gate(last[0]) && SimTime::from_timestamp(row.started) <= end_of(last) + GATE_JOIN
            });
        if joins {
            items.last_mut().expect("checked").push(row);
        } else {
            items.push(vec![row]);
        }
    }
    items
}

fn steps_of(segment: &mut Segment) -> &mut Vec<Step> {
    match segment {
        Segment::Work(steps) | Segment::Conflict(steps) | Segment::FixLoop { steps, .. } => steps,
        Segment::Gate(_) | Segment::End(_) => unreachable!("only open segments collect steps"),
    }
}

/// The recorded fix loops, by the families their gate failed in.
#[derive(Clone, Debug, Default)]
pub struct LoopLibrary {
    all: Vec<Vec<Step>>,
    /// Indexes into `all`, by family.
    by_family: BTreeMap<String, Vec<usize>>,
}

impl LoopLibrary {
    /// Every fix loop of `traces`.
    pub fn new<'a>(traces: impl IntoIterator<Item = &'a Trace>) -> Self {
        let mut library = LoopLibrary::default();
        for segment in traces.into_iter().flatten() {
            if let Segment::FixLoop { families, steps } = segment {
                let index = library.all.len();
                library.all.push(steps.clone());
                for family in families {
                    library
                        .by_family
                        .entry(family.clone())
                        .or_default()
                        .push(index);
                }
            }
        }
        library
    }

    /// A loop for a failure in `family`, drawn uniformly.
    pub fn draw(&self, family: &str, rng: &mut Rng) -> Vec<Step> {
        let pool: Vec<usize> = match self.by_family.get(family) {
            Some(list) if list.len() >= MIN_FAMILY_LOOPS => list.clone(),
            _ => (0..self.all.len()).collect(),
        };
        if pool.is_empty() {
            return vec![Step::Think(DEFAULT_LOOP)];
        }
        let pick = pool[rng.below(pool.len() as u64) as usize];
        self.all[pick].clone()
    }
}

/// `steps` with every think gap and command scaled by `factor`, for a loop that fixes several
/// failures at once.
pub fn scaled(steps: &[Step], factor: f64) -> Vec<Step> {
    steps
        .iter()
        .map(|step| match step {
            Step::Think(span) => Step::Think(Span::from_secs_f64(span.as_secs_f64() * factor)),
            Step::Run(c) => Step::Run(RecordedCommand {
                cpu_s: c.cpu_s * factor,
                wall_s: c.wall_s * factor,
                ..c.clone()
            }),
        })
        .collect()
}

/// The length of `steps` on an idle machine: think plus the commands' wall time.
pub fn length(steps: &[Step]) -> Span {
    let secs: f64 = steps
        .iter()
        .map(|s| match s {
            Step::Think(span) => span.as_secs_f64(),
            Step::Run(c) => c.wall_s,
        })
        .sum();
    Span::from_secs_f64(secs)
}
