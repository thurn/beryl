//! The types parts exchange: identifiers, events, the queue that orders them, the effects a part
//! returns, and the log rows metrics read.
//!
//! Ties in [`EventQueue`] break by the order of scheduling, so a run is the same on every
//! machine.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use serde::{Deserialize, Serialize};

use crate::state::State;
use crate::time::SimTime;
use crate::world::CommandSpec;

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident($inner:ty);)*) => {$(
        $(#[$doc])*
        #[derive(
            Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        pub struct $name(pub $inner);
    )*};
}

ids! {
    /// A command started in the run.
    CommandId(u64);
    /// A machine: its index in the snapshot's `machines` table.
    MachineId(u32);
    /// A worker session.
    SessionId(u32);
    /// A ticket: its index in the snapshot's `tickets` table, or past its end for a ticket the
    /// run filed.
    TicketId(u32);
    /// A commit on `staging`: its index in [`State::staging`].
    CommitId(u32);
    /// A build tree.
    TreeId(u32);
    /// A latent defect.
    DefectId(u32);
}

/// Something that happens at a moment.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    CommandDone(CommandId),
    /// The ledger stopped an `idle` command early, `cpu_s` CPU seconds in. It comes just before
    /// the command's [`Event::CommandDone`].
    CommandStopped {
        id: CommandId,
        cpu_s: f64,
    },
    AgentWake(SessionId),
    TicketReady(TicketId),
    StagingMoved(CommitId),
    TipRoundStep(MachineId),
    UpkeepPass,
    LoadSample(MachineId),
    /// The scenario's `[[change]]` at this index takes effect.
    ScenarioChange(usize),
    End,
}

struct Entry {
    at: SimTime,
    seq: u64,
    event: Event,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        (self.at, self.seq) == (other.at, other.seq)
    }
}

impl Eq for Entry {}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Entry {
    // Reversed, so the max-heap pops the earliest moment, and within it the first scheduled.
    fn cmp(&self, other: &Self) -> Ordering {
        (other.at, other.seq).cmp(&(self.at, self.seq))
    }
}

/// Events in order of time, ties in order of scheduling.
#[derive(Default)]
pub struct EventQueue {
    heap: BinaryHeap<Entry>,
    seq: u64,
}

impl EventQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, at: SimTime, event: Event) {
        self.heap.push(Entry {
            at,
            seq: self.seq,
            event,
        });
        self.seq += 1;
    }

    pub fn pop(&mut self) -> Option<(SimTime, Event)> {
        self.heap.pop().map(|e| (e.at, e.event))
    }

    pub fn peek_time(&self) -> Option<SimTime> {
        self.heap.peek().map(|e| e.at)
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }
}

/// What a part asks for while handling an event: events to schedule, commands to start and
/// rows to log.
#[derive(Clone, Debug, Default)]
pub struct Effects {
    pub at: Vec<(SimTime, Event)>,
    pub start: Vec<CommandSpec>,
    pub log: Vec<LogRow>,
}

impl Effects {
    pub fn schedule(&mut self, at: SimTime, event: Event) {
        self.at.push((at, event));
    }

    pub fn start(&mut self, spec: CommandSpec) {
        self.start.push(spec);
    }

    pub fn log(&mut self, at: SimTime, what: Logged) {
        self.log.push(LogRow { at, what });
    }
}

/// One part of the model. Each event is handed to every part in a fixed order.
pub trait Part {
    fn handle(&mut self, now: SimTime, ev: &Event, state: &mut State, fx: &mut Effects);
}

/// One row of the run's log, which is everything metrics read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogRow {
    pub at: SimTime,
    pub what: Logged,
}

/// How a claim ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaimEnd {
    Landed,
    Released,
    Closed,
    Stopped,
}

/// Where a defect was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// By a check the worker ran in its own tree.
    Agent,
    /// By the landing gate.
    Gate,
    /// By the build recheck of a replayed landing.
    Recheck,
    /// By tip verification before `master` moved.
    Tip,
    /// By the checks tip verification runs after `master` moved.
    Post,
    /// By exploration.
    Explore,
}

/// The kind of ticket the run filed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FiledKind {
    Regression,
    Flaky,
    Justiciar,
    /// A ticket to get `master` moving (`[upkeep] master_mover_after_minutes`); dispatched and let
    /// past a freeze as a justiciar ticket is.
    MasterMover,
    Emergency,
    Exploration,
    /// The work of writing a replacement check (`[checks] replace.<family>.engineering_hours`).
    CheckEngineering,
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Logged {
    CommandFinished {
        spec: CommandSpec,
        started: SimTime,
        queued_s: f64,
        cpu_s: f64,
    },
    Claimed {
        ticket: TicketId,
        session: SessionId,
        machine: MachineId,
    },
    Released {
        ticket: TicketId,
        session: SessionId,
        how: ClaimEnd,
    },
    GateEnded {
        ticket: TicketId,
        attempt: u32,
        failures: u32,
    },
    Landed {
        ticket: TicketId,
        commit: CommitId,
    },
    GreenMoved {
        commit: CommitId,
    },
    MasterMoved {
        commit: CommitId,
        /// Seconds the oldest commit `master` now reaches waited on `staging`.
        pre_master_s: f64,
        /// Billions of instructions of the check runs that passed before the move, at the
        /// commit it moved to: test execution only, never a listing, a build or a build check.
        billions_before: f64,
    },
    TipRoundEnded {
        machine: MachineId,
        commit: CommitId,
        passed: bool,
    },
    RegressionFiled {
        check: String,
        culprit: Option<CommitId>,
        ticket: TicketId,
    },
    Reverted {
        culprit: CommitId,
        revert: CommitId,
    },
    DefectIntroduced {
        defect: DefectId,
        commit: CommitId,
    },
    DefectDetected {
        defect: DefectId,
        stage: Stage,
    },
    DefectFixed {
        defect: DefectId,
    },
    FreezeStarted,
    FreezeEnded,
    TicketFiled {
        ticket: TicketId,
        kind: FiledKind,
    },
    /// One upkeep pass's idle capacity: cores free under the 70% busy cap before exploration
    /// was sized, and the cores exploration was given (both held for the 60 seconds of a pass).
    IdleCapacity {
        available_cores: f64,
        explored_cores: u32,
    },
    WorkerState {
        machine: MachineId,
        busy: u32,
        idle: u32,
    },
}
