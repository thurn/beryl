//! What several parts read and write: tickets, sessions, the commits on `staging`, the positions
//! of `green` and `master`, the check records, open regressions, the emergency in force and the
//! scenario in force.

use std::collections::{BTreeMap, BTreeSet};

use ignite_daemon::sched::Urgency;

use ignite_core::score::{AreaRecord, Cost};
use serde::Serialize;

use crate::events::{CommitId, DefectId, FiledKind, MachineId, SessionId, TicketId};
use crate::scenario::{MachineState, Scenario};
use crate::time::SimTime;
use crate::world::CommandSpec;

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

/// A machine's cores and state at one moment, as the world part has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FleetMachine {
    pub cores: u32,
    pub state: MachineState,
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

/// Every check's record, by name, with each family's checks indexed: a snapshot can hold
/// hundreds of thousands of checks, and parts ask for one family's checks in every round.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckBook {
    checks: BTreeMap<String, CheckRecord>,
    /// The checks of each family, in name order.
    families: BTreeMap<String, BTreeSet<String>>,
    /// Counts the changes to which checks are in the book and which are on, so that a part can
    /// keep what it derived from them until the next change.
    version: u64,
}

impl CheckBook {
    pub fn insert(&mut self, name: String, record: CheckRecord) {
        let family = record.family.clone();
        if let Some(old) = self.checks.insert(name.clone(), record)
            && old.family != family
            && let Some(names) = self.families.get_mut(&old.family)
        {
            names.remove(&name);
        }
        self.families.entry(family).or_default().insert(name);
        self.version += 1;
    }

    pub fn get(&self, name: &str) -> Option<&CheckRecord> {
        self.checks.get(name)
    }

    /// A record to change its areas or cost in a test. Its family and `on` never change this
    /// way, as the family index and [`CheckBook::version`] would not see it.
    #[cfg(test)]
    pub fn get_mut(&mut self, name: &str) -> Option<&mut CheckRecord> {
        self.checks.get_mut(name)
    }

    /// Switches `name` on or off.
    pub fn set_on(&mut self, name: &str, on: bool) {
        if let Some(record) = self.checks.get_mut(name)
            && record.on != on
        {
            record.on = on;
            self.version += 1;
        }
    }

    /// Changes whenever a check is added or switched on or off.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Every check, in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &CheckRecord)> {
        self.checks.iter()
    }

    /// Every family with a check in the book, in name order.
    pub fn family_names(&self) -> impl Iterator<Item = &String> {
        self.families
            .iter()
            .filter(|(_, names)| !names.is_empty())
            .map(|(family, _)| family)
    }

    /// The checks of `family`, in name order.
    pub fn family<'a>(
        &'a self,
        family: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a CheckRecord)> {
        self.families
            .get(family)
            .into_iter()
            .flatten()
            .filter_map(|name| self.checks.get_key_value(name.as_str()))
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
    /// `[upkeep] defer_unproven` switched the check off when this was filed; the landing of
    /// `ticket` switches it on again.
    pub deferred: bool,
}

/// The emergency in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Emergency {
    pub ticket: Option<TicketId>,
    pub since: SimTime,
}

/// A gate a worker asks for. The gate part takes it from [`State::gate_requests`], runs it, and
/// answers in [`State::gate_reports`] under the same session, waking the worker with
/// `Event::AgentWake` at each failure it reports and when the gate ends. A request from a session
/// whose earlier gate is still running replaces that gate.
#[derive(Clone, Debug, PartialEq)]
pub struct GateRequest {
    pub session: SessionId,
    pub ticket: TicketId,
    pub machine: MachineId,
    /// The ticket's gates so far in this run, this one included.
    pub attempt: u32,
    /// An `ignite land` gate, which lands the ticket on `staging` when it passes. The worker asks
    /// for one only when [`State::landing_allowed`] says it may land.
    pub land: bool,
    /// The recorded gate's commands, with the session and ticket filled in, for ratio
    /// adjustment; empty for a gate with no history.
    pub recorded: Vec<CommandSpec>,
    /// The families the recorded gate failed in.
    pub recorded_failures: Vec<String>,
    /// Defects the worker's fix loops removed since its last gate, which the gate part fixes
    /// (`Defects::fix`) before it decides failures.
    pub fixed: Vec<DefectId>,
}

/// One failed family of a gate.
#[derive(Clone, Debug, PartialEq)]
pub struct GateFailure {
    pub family: String,
    /// When the gate reported it.
    pub at: SimTime,
    /// The defects it detected; empty for a failure no defect explains.
    pub defects: Vec<DefectId>,
}

/// The gate part's answer to a [`GateRequest`]. The worker reads only the failures and the end
/// whose moments have come, so the gate part may write them ahead of time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GateReport {
    pub attempt: u32,
    pub failures: Vec<GateFailure>,
    /// When the gate ended, once known.
    pub ended: Option<SimTime>,
    /// The gate passed, but the landings freeze refused its landing and `upkeep.on_freeze` is
    /// `"release"`: the worker releases the ticket with its work kept.
    pub frozen: bool,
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
    /// The kind of every ticket the run filed itself (upkeep, tip rounds), by ticket.
    pub filed: BTreeMap<TicketId, FiledKind>,
    /// The open master-lag justiciar ticket, while one is open: tip work before `master` moves
    /// runs as an emergency (see [`State::tip_urgency`]).
    pub justiciar: Option<TicketId>,
    /// Defects detected by any stage, which no longer count as escaped.
    pub detected_defects: BTreeSet<DefectId>,
    /// Defects a landing has fixed.
    pub fixed_defects: BTreeSet<DefectId>,
    /// Cores in use on each machine, which the world part keeps current. A machine that is not
    /// listed is idle.
    pub busy_cores: BTreeMap<MachineId, f64>,
    /// Each machine's scheduled cores and state as the world sees them after the scenario's
    /// `[fleet]` overrides, refreshed by the world at every upkeep pass. Upkeep reads it, so
    /// exploration obeys the same overrides as the ledger.
    pub fleet: BTreeMap<MachineId, FleetMachine>,
    /// Gates workers have asked for and the gate part has not yet taken.
    pub gate_requests: Vec<GateRequest>,
    /// The gate part's answers, by the session that asked.
    pub gate_reports: BTreeMap<SessionId, GateReport>,
    /// Tickets the run made from a recorded ticket (a supplied copy, or a filed ticket whose
    /// trace was drawn from one), each with that ticket: the defects part gives the copy its
    /// original's defects (`Defects::copy_for`).
    pub copies: BTreeMap<TicketId, TicketId>,
    /// Snapshot tickets labelled `justiciar` or `incident` ([`EMERGENCY_LABELS`]), which the
    /// daemon runs as emergencies and the landings freeze lets land.
    pub emergency_labelled: BTreeSet<TicketId>,
}

/// The labels whose tickets' `agent` and `land` commands the daemon runs as emergencies, and
/// which a freeze's upkeep pass lists as allowed to land ("The landings freeze" in
/// `docs/ignite.md`).
pub use ignite_daemon::supervise::priority::EMERGENCY_LABELS;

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

    /// Adds a ticket the run files itself, ready to be worked, and returns its ID: the next one
    /// past every ticket so far, so it never collides with a snapshot ticket or an earlier filing.
    pub fn file_ticket(
        &mut self,
        name: String,
        product: bool,
        priority: i64,
        kind: FiledKind,
    ) -> TicketId {
        let id = TicketId(self.tickets.keys().next_back().map_or(0, |t| t.0 + 1));
        self.tickets.insert(
            id,
            SimTicket {
                id,
                name,
                epic: None,
                product,
                priority,
                status: TicketStatus::Ready,
            },
        );
        self.filed.insert(id, kind);
        id
    }

    /// Removes and returns the open regressions that `pick` selects, switching on each check that
    /// `[upkeep] defer_unproven` switched off when it was filed (the hub switches such a check on
    /// when its regression's landing is pushed, "Flaky checks" in `docs/ignite.md`).
    pub fn close_regressions(
        &mut self,
        pick: impl Fn(&OpenRegression) -> bool,
    ) -> Vec<OpenRegression> {
        let (closed, open): (Vec<OpenRegression>, Vec<OpenRegression>) =
            std::mem::take(&mut self.regressions)
                .into_iter()
                .partition(|r| pick(r));
        self.regressions = open;
        for r in &closed {
            if r.deferred {
                self.checks.set_on(&r.check, true);
            }
        }
        closed
    }

    /// Whether `ticket` is still open (not landed or closed).
    pub fn is_open(&self, ticket: TicketId) -> bool {
        self.tickets
            .get(&ticket)
            .is_some_and(|t| !matches!(t.status, TicketStatus::Landed | TicketStatus::Closed))
    }

    /// Whether `ticket` may land now. During a freeze only regression, justiciar, incident and
    /// emergency tickets may, as each upkeep pass of a freeze lists them ("The landings freeze"
    /// in `docs/ignite.md`); otherwise every ticket may.
    pub fn landing_allowed(&self, ticket: TicketId) -> bool {
        if !self.frozen {
            return true;
        }
        self.regressions.iter().any(|r| r.ticket == ticket)
            || self.emergency_labelled.contains(&ticket)
            || matches!(
                self.filed.get(&ticket),
                Some(
                    FiledKind::Regression
                        | FiledKind::Justiciar
                        | FiledKind::MasterMover
                        | FiledKind::Emergency
                )
            )
    }

    /// The urgency of an `agent` or `land` command of `ticket`, as the daemon's
    /// `AgentPriority::place` decides it: an emergency for an open ticket labelled `justiciar` or
    /// `incident` (a snapshot ticket in [`State::emergency_labelled`], or a ticket the run filed
    /// as a justiciar, master-mover or recovery ticket), and for a ticket the emergency in force
    /// lets land (its own ticket, and during a freeze every ticket [`State::landing_allowed`]
    /// lets past it). The daemon's function reads the hub's mirror and the machine's tree
    /// table, so this follows it instead of calling it. A rushed session has no counterpart in
    /// the snapshot.
    pub fn ticket_urgency(&self, ticket: TicketId) -> Option<Urgency> {
        if !self.is_open(ticket) {
            return None;
        }
        let labelled = self.emergency_labelled.contains(&ticket)
            || matches!(
                self.filed.get(&ticket),
                Some(FiledKind::Justiciar | FiledKind::MasterMover | FiledKind::Emergency)
            );
        let let_land = self.emergency.as_ref().is_some_and(|e| {
            e.ticket == Some(ticket) || (self.frozen && self.landing_allowed(ticket))
        });
        (labelled || let_land).then_some(Urgency::Emergency)
    }

    /// The urgency of the tip round's work before `master` moves: an emergency while a master-lag
    /// justiciar ticket is open.
    pub fn tip_urgency(&self) -> Option<Urgency> {
        self.justiciar
            .filter(|t| self.is_open(*t))
            .map(|_| Urgency::Emergency)
    }
}
