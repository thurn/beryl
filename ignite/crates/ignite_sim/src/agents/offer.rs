//! Dispatch: which ready ticket goes to which machine's free worker slot, by the hub's own order
//! (`ignite_core::dispatch`) and epic shares (`ignite_core::shares`), and how many slots each
//! machine has.
//!
//! Assumptions:
//!
//! - A machine has its snapshot `worker_slots`, or the scenario's `[fleet]` `workers`, while it is
//!   `active`; a `checks-only` or `off` machine takes no worker. The state is read as the world
//!   reads it (`World::machine_state`): the scenario's override, else the snapshot's span, else
//!   `active`.
//! - A `cloud` machine takes workers only between its first and last record when
//!   `[fleet] cloud = "snapshot"`, never when `"off"`, and with `cloud = N` the first cloud
//!   machine of the snapshot holds `N` slots for the whole run and the others none: the
//!   snapshot records each container as a machine, and a fixed count needs only one of them.
//! - Every ready ticket fits every machine's cores and platform: the snapshot holds no ticket's
//!   expected cores, pins, needs or required families, so admission never refuses one. The
//!   hub's improvement share is not modelled (the snapshot marks no improvement ticket), and no
//!   ticket is pinned to a tier, so any worker suits any ticket.
//! - Among a machine's free slots, `dispatch::pick_worker` chooses the one whose last ticket
//!   shared the most files, as the hub does among idle workers.
//! - An epic's allocation is its snapshot `allocations` row in force (the latest at or before
//!   the moment), rounded; an epic with none counts as 1, as `shares` says. A ticket's
//!   allocation within its group follows its priority (`shares::legacy_priority`).

use std::collections::BTreeMap;

use ignite_core::config::Os;
use ignite_core::dispatch::{self, ReadyTicket, SavedWork, TicketKind};
use ignite_core::ids;
use ignite_core::pins::Pins;
use ignite_core::protocol::hub::{IdleWorker, MachineFree};
use ignite_core::shares::{self, EpicDemand, Group};

use crate::events::{FiledKind, MachineId, TicketId};
use crate::scenario::{Cloud, CloudMode, MachineState, Scenario};
use crate::snapshot::Snapshot;
use crate::state::{State, TicketStatus};
use crate::time::SimTime;

use super::supply::Book;

/// One machine's worker slots as dispatch sees them.
#[derive(Clone, Debug)]
pub(super) struct Seat {
    pub id: MachineId,
    pub name: String,
    os: Os,
    cloud: bool,
    /// The first cloud machine of the snapshot, which holds `cloud = N` slots.
    first_cloud: bool,
    span: (Option<SimTime>, Option<SimTime>),
    row_slots: u32,
    states: Vec<(SimTime, Option<SimTime>, MachineState)>,
}

impl Seat {
    pub fn all(snapshot: &Snapshot) -> Vec<Seat> {
        let mut seen_cloud = false;
        snapshot
            .machines
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let cloud = row.kind == "cloud";
                let first_cloud = cloud && !seen_cloud;
                seen_cloud |= cloud;
                let mut states: Vec<_> = snapshot
                    .machine_states
                    .iter()
                    .filter(|s| s.machine == row.name)
                    .map(|s| {
                        (
                            SimTime::from_timestamp(s.began),
                            s.ended.map(SimTime::from_timestamp),
                            parse_state(&s.state),
                        )
                    })
                    .collect();
                states.sort_by_key(|&(began, _, _)| began);
                Seat {
                    id: MachineId(u32::try_from(index).unwrap_or(u32::MAX)),
                    name: row.name.clone(),
                    os: match row.os.as_str() {
                        "macos" => Os::Macos,
                        "windows" => Os::Windows,
                        _ => Os::Linux,
                    },
                    cloud,
                    first_cloud,
                    span: (
                        row.first.map(SimTime::from_timestamp),
                        row.last.map(SimTime::from_timestamp),
                    ),
                    row_slots: row.worker_slots,
                    states,
                }
            })
            .collect()
    }

    fn state_at(&self, now: SimTime, scenario: &Scenario) -> MachineState {
        if let Some(state) = scenario.fleet.machine.get(&self.name).and_then(|o| o.state) {
            return state;
        }
        self.states
            .iter()
            .rev()
            .find(|&&(began, ended, _)| began <= now && ended.is_none_or(|e| now < e))
            .map_or(MachineState::Active, |&(_, _, state)| state)
    }

    /// The worker slots the machine has at `now`.
    pub fn slots(&self, now: SimTime, scenario: &Scenario) -> u32 {
        if self.state_at(now, scenario) != MachineState::Active {
            return 0;
        }
        let slots = scenario
            .fleet
            .machine
            .get(&self.name)
            .and_then(|o| o.workers)
            .unwrap_or(self.row_slots);
        if !self.cloud {
            return slots;
        }
        match scenario.fleet.cloud {
            Cloud::Mode(CloudMode::Off) => 0,
            Cloud::Sessions(n) => {
                if self.first_cloud {
                    n
                } else {
                    0
                }
            }
            Cloud::Mode(CloudMode::Snapshot) => {
                let (first, last) = self.span;
                let open = first.is_none_or(|f| f <= now) && last.is_none_or(|l| now <= l);
                if open { slots } else { 0 }
            }
        }
    }
}

fn parse_state(text: &str) -> MachineState {
    match text {
        "checks-only" => MachineState::ChecksOnly,
        "off" => MachineState::Off,
        _ => MachineState::Active,
    }
}

fn ticket_id(id: TicketId) -> ids::TicketId {
    ids::TicketId::new(format!("T{}", id.0)).expect("T and digits is a ticket ID")
}

fn from_ticket_id(id: &ids::TicketId) -> TicketId {
    TicketId(id.as_str()[1..].parse().expect("made by ticket_id"))
}

fn slot_id(slot: usize) -> ids::SessionId {
    ids::SessionId::new(format!("slot-{slot}")).expect("a token")
}

/// The group a ticket shares workers in.
fn group(epic: Option<&str>, epics: &BTreeMap<String, usize>) -> Group {
    epic.and_then(|e| epics.get(e)).map_or(Group::General, |i| {
        shares::group_of(&[(
            ids::TicketId::new(format!("E{i}")).expect("E and digits is a ticket ID"),
            None,
        )])
    })
}

/// What dispatch needs of a run's tickets and epics.
pub(super) struct Offer<'a> {
    pub book: &'a Book,
    pub state: &'a State,
    pub now: SimTime,
}

impl Offer<'_> {
    /// Whether `ticket` may be offered now: ready, with a trace left to replay.
    pub fn offerable(&self, ticket: TicketId) -> bool {
        self.state
            .tickets
            .get(&ticket)
            .is_some_and(|t| t.status == TicketStatus::Ready)
            && self.book.has_trace(ticket)
    }

    fn ready_ticket(&self, ticket: TicketId) -> ReadyTicket {
        let sim = &self.state.tickets[&ticket];
        let info = self.book.info(ticket);
        let filed = self.state.filed.get(&ticket).copied();
        let regression = filed == Some(FiledKind::Regression)
            || self.state.regressions.iter().any(|r| r.ticket == ticket)
            || info.is_some_and(|i| i.regression);
        let mut labels = info.map(|i| i.labels.clone()).unwrap_or_default();
        if matches!(filed, Some(FiledKind::Justiciar | FiledKind::MasterMover)) {
            labels.push(dispatch::JUSTICIAR.to_owned());
        }
        let priority = u8::try_from(sim.priority.clamp(0, 4)).unwrap_or(2);
        let own = shares::legacy_priority(priority);
        ReadyTicket {
            id: ticket_id(ticket),
            kind: if regression {
                TicketKind::Regression
            } else {
                TicketKind::Ordinary
            },
            holds_tip: false,
            saved_work: if self.book.finished(ticket) {
                SavedWork::Finished
            } else {
                SavedWork::None
            },
            epic: group(sim.epic.as_deref(), self.book.epics()),
            allocation: own.unwrap_or(shares::DEFAULT_TICKET_ALLOCATION),
            inherited_weight: own.is_none().then(|| {
                sim.epic
                    .as_deref()
                    .and_then(|e| self.book.epics().get(e))
                    .and_then(|&i| self.book.allocation(i, self.now))
                    .unwrap_or(shares::DEFAULT_GENERAL_ALLOCATION)
            }),
            chain: info.map_or(0, |i| i.chain),
            created_at: info.map_or(self.now, |i| i.created).timestamp(),
            labels,
            expected_cores: 0.0,
            needs_build_slot: false,
            families: Vec::new(),
            explicit_families: false,
            files: info.map(|i| i.files.clone()).unwrap_or_default(),
            saved_files: Vec::new(),
            saving: None,
            pins: Pins::default(),
            needs_os: None,
            needs: Vec::new(),
        }
    }

    /// Every offerable ticket, in ticket order.
    pub fn ready(&self) -> Vec<ReadyTicket> {
        self.state
            .tickets
            .keys()
            .filter(|t| self.offerable(**t))
            .map(|t| self.ready_ticket(*t))
            .collect()
    }

    /// The groups in the order shares give them the next worker.
    fn epic_order(&self, ready: &[ReadyTicket]) -> Vec<Group> {
        let mut demand: BTreeMap<Group, (u32, u32)> = BTreeMap::new();
        for t in ready {
            demand.entry(t.epic.clone()).or_default().0 += 1;
        }
        for session in self.state.sessions.values() {
            let epic = self.state.tickets[&session.ticket].epic.as_deref();
            demand.entry(group(epic, self.book.epics())).or_default().1 += 1;
        }
        let epics: Vec<EpicDemand> = demand
            .into_iter()
            .map(|(epic, (ready, held))| EpicDemand {
                allocation: match &epic {
                    Group::Epic(id) => id.as_str()[1..]
                        .parse()
                        .ok()
                        .and_then(|i| self.book.allocation(i, self.now)),
                    _ => None,
                },
                epic,
                max_workers: None,
                ready,
                held,
            })
            .collect();
        shares::epic_order(&epics)
    }

    /// The ticket `seat` takes next and the free slot that gets it, of `free` slots each with
    /// its last ticket's files.
    pub fn next(&self, seat: &Seat, free: &[(usize, Vec<String>)]) -> Option<(TicketId, usize)> {
        if free.is_empty() {
            return None;
        }
        let ready = self.ready();
        if ready.is_empty() {
            return None;
        }
        let epic_order = self.epic_order(&ready);
        let machine = MachineFree {
            machine: ids::MachineId::new(format!("m{}", seat.id.0)).expect("a token"),
            os: seat.os,
            idle_workers: free
                .iter()
                .map(|(slot, _)| IdleWorker {
                    session: slot_id(*slot),
                    app: "sim".to_owned(),
                    models: Vec::new(),
                    model_ids: BTreeMap::new(),
                    default_model: None,
                })
                .collect(),
            free_ticket_trees: u32::try_from(free.len()).unwrap_or(u32::MAX),
            free_cores: f64::from(u32::MAX),
            admit_cores: None,
            pressure: None,
            families: Vec::new(),
            name: Some(seat.name.clone()),
            justiciar_only: false,
            master_only: false,
            explain: false,
            room: None,
            offers: None,
            cloud: false,
            refuse_paths: Vec::new(),
        };
        let last_files: Vec<(ids::SessionId, Vec<String>)> = free
            .iter()
            .map(|(slot, files)| (slot_id(*slot), files.clone()))
            .collect();
        // No ticket carries a `tier:` label the simulated workers could lack: every worker
        // suits every ticket.
        let untiered: Vec<ReadyTicket> = ready
            .into_iter()
            .map(|mut t| {
                t.labels.retain(|l| !l.starts_with("tier:"));
                t
            })
            .collect();
        dispatch::next_ticket_with(&machine, &untiered, &epic_order, None, |ticket| {
            dispatch::pick_worker(&machine, ticket, &last_files, |_| true).map(|session| {
                let slot: usize = session.as_str()["slot-".len()..]
                    .parse()
                    .expect("made by slot_id");
                (from_ticket_id(&ticket.id), slot)
            })
        })
    }
}
