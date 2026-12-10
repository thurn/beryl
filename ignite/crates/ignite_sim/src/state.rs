//! What several parts read and write: tickets, sessions, the commits on `staging`, the positions
//! of `green` and `master`, the check records, open regressions, the emergency in force and the
//! scenario in force.

use std::collections::BTreeMap;

use ignite_core::score::{AreaRecord, Cost};
use serde::Serialize;

use crate::events::{CommitId, DefectId, MachineId, SessionId, TicketId};
use crate::scenario::Scenario;
use crate::time::SimTime;

/// Where a ticket is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum TicketStatus {
    /// Waiting on another ticket.
    Blocked,
    Ready,
    Claimed(SessionId),
    Landed,
    Closed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimTicket {
    pub id: TicketId,
    /// The ticket's ID in the snapshot, or a made-up one for a ticket the run filed.
    pub name: String,
    pub epic: Option<String>,
    pub product: bool,
    pub priority: i64,
    pub status: TicketStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimSession {
    pub id: SessionId,
    pub ticket: TicketId,
    pub machine: MachineId,
    pub started: SimTime,
}

/// How a commit reached `staging`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Landing {
    /// A ticket's landing; `replayed` when its verdict was earned on an older base.
    Ticket { ticket: TicketId, replayed: bool },
    /// The revert of an earlier commit.
    Revert { culprit: CommitId },
}

/// One commit on `staging`.
#[derive(Clone, Debug, PartialEq)]
pub struct SimCommit {
    pub id: CommitId,
    pub landing: Landing,
    pub areas: Vec<String>,
    pub files: Vec<String>,
    pub defects: Vec<DefectId>,
    pub at: SimTime,
}

/// One check's record, which scoring reads.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckRecord {
    pub family: String,
    pub cost: Cost,
    /// Runs and failures after changes to each area.
    pub areas: BTreeMap<String, AreaRecord>,
    pub on: bool,
    pub protected: bool,
}

/// Every check's record, by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckBook {
    checks: BTreeMap<String, CheckRecord>,
}

impl CheckBook {
    pub fn insert(&mut self, name: String, record: CheckRecord) {
        self.checks.insert(name, record);
    }

    pub fn get(&self, name: &str) -> Option<&CheckRecord> {
        self.checks.get(name)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut CheckRecord> {
        self.checks.get_mut(name)
    }

    /// Every check, in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &CheckRecord)> {
        self.checks.iter()
    }

    /// The checks of `family`, in name order.
    pub fn family<'a>(
        &'a self,
        family: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a CheckRecord)> {
        self.checks.iter().filter(move |(_, r)| r.family == family)
    }

    /// Adds one run, and a failure if `failed`, to `name`'s record in `area`.
    pub fn record(&mut self, name: &str, area: &str, failed: bool) {
        if let Some(check) = self.checks.get_mut(name) {
            let entry = check.areas.entry(area.to_owned()).or_default();
            entry.runs += 1;
            entry.failures += u32::from(failed);
        }
    }

    pub fn len(&self) -> usize {
        self.checks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.checks.is_empty()
    }
}

/// A regression ticket the run has open.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenRegression {
    pub check: String,
    pub ticket: TicketId,
    pub culprit: Option<CommitId>,
    pub filed: SimTime,
}

/// The emergency in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Emergency {
    pub ticket: Option<TicketId>,
    pub since: SimTime,
}

/// The shared state of a run.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub scenario: Scenario,
    /// How many of the scenario's `[[change]]` entries have taken effect.
    pub timeline: usize,
    pub tickets: BTreeMap<TicketId, SimTicket>,
    pub sessions: BTreeMap<SessionId, SimSession>,
    pub staging: Vec<SimCommit>,
    pub green: Option<CommitId>,
    pub master: Option<CommitId>,
    pub checks: CheckBook,
    pub regressions: Vec<OpenRegression>,
    pub emergency: Option<Emergency>,
    /// Whether upkeep's freeze holds ordinary landings.
    pub frozen: bool,
}

impl State {
    pub fn new(scenario: Scenario) -> Self {
        State {
            scenario,
            ..State::default()
        }
    }

    /// The newest commit on `staging`.
    pub fn tip(&self) -> Option<CommitId> {
        self.staging.last().map(|c| c.id)
    }
}
