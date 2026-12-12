//! The queue snapshot behind `POST /next`: every ready ticket as `ignite_core::dispatch` sees it,
//! each group's allocation of workers, whether improvements are under their share, and each idle
//! worker's last files. The hub keeps no model of a machine's load; it reads what the machine
//! says it has free and the tickets in the database.
//!
//! What the hub cannot know is left out rather than guessed:
//!
//! - Dispatch reads file paths and explicit crate scope from a ticket's body and acceptance
//!   criteria. Areas are the first two directories of those files because workspace package
//!   roots are in each machine's `ignite.toml`.
//! - Dispatch resolves machine and provider pins independently through the ticket's ancestors.
//! - The backlog's ratios for the improvement share come from `crate::rules::backlog`, which
//!   reads last week's use from `meta`, never from `metrics` inside this transaction.
//!
//! Not every ready ticket is offered (see [`Snapshot::offered`]): only a ticket under an active
//! epic, under no epic, or one the hub filed itself, never one set aside for a person. While the
//! machine's hand-offs are paused only a ticket that holds `master` back is offered, and nothing
//! while every machine's are (see `dispatch_held.rs`).

use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::Connection;

use ignite_core::admission::{self, Worked};
use ignite_core::config::Os;
use ignite_core::dispatch::{self, ReadyTicket, SavedWork, TicketKind};
use ignite_core::dispatch_pressure::{Budget, DispatchPressure};
use ignite_core::fleet::{Allocations, FleetSettings, MachineState};
use ignite_core::ids::{CheckName, MachineId, SessionId, TicketId};
use ignite_core::pins::Pins;
use ignite_core::protocol::hub::{MachineFree, Reservation};
use ignite_core::protocol::tickets::{LandedWork, Saving, Status, Ticket, TicketType};
use ignite_core::shares::{self, Group, Source, Unit};
use ignite_core::time::Timestamp;
use ignite_store::hub::{flaky_triage, fleet, fleet_settings, provider_usage, releases, tickets};
use ignite_store::{Result, StoreError};

use super::{families::Requirements, mix, placement, usage};
use crate::upkeep::filing::{SOURCE_FIELDS, allocation_source};
use crate::upkeep::regressions;

#[path = "dispatch_allocation.rs"]
mod allocation;
#[path = "dispatch_held.rs"]
pub(super) mod held;
#[path = "dispatch_pins.rs"]
mod pins;
use held::Paused;
#[path = "dispatch_capacity.rs"]
mod capacity;
#[path = "dispatch_named_files.rs"]
mod files;
#[path = "dispatch_improvements.rs"]
mod improvements;
use improvements::improvements_due;
#[path = "dispatch_shed.rs"]
pub(super) mod shed;
use files::{areas, named_implementation_files, resolved_files};
pub use files::{
    crate_directories, edit_crates, named_files, named_files_in_repository, resolve_named_file,
    ticket_needs,
};

#[path = "dispatch_choice.rs"]
pub mod choice;
use choice::{Candidate, Cap, Choice, Pick, reserve};
#[path = "dispatch_snapshot.rs"]
pub(super) mod machine_snapshot;
#[path = "dispatch_placeable.rs"]
pub mod placeable;
#[path = "dispatch_view.rs"]
pub mod view;

const HOLDS_ONE: &str = "this machine already works a ticket that holds master back";

/// The ticket to reserve for `free`'s machine, or why there is none ([`dispatch::why_nothing`]).
/// It only reads, so it can run in a snapshot that holds no write lock; [`choice::commit`] then
/// writes the reservation after checking that the ticket is still free.
pub fn next(conn: &Connection, free: &MachineFree, now: Timestamp) -> Result<Choice> {
    let machine = free.machine.as_str();
    let settings = fleet_settings::settings(conn)?;
    let name = free.name.as_deref().unwrap_or(machine);
    let state = settings.machine(name).state;
    let paused = held::paused(conn, free, state, now)?;
    if paused == Paused::Everything {
        let reason = if state == MachineState::Off {
            "this machine is off"
        } else {
            "hand-offs are paused on every machine"
        };
        return Ok(Choice::wait(reason.to_owned()));
    }
    if free.room.is_none() {
        let retry = held::retry_reservation(conn, free, paused, now)?;
        let pick = match retry.found {
            Some(reservation) => Some(Pick::Again {
                reservation,
                blocked: retry.blocked,
            }),
            None if !retry.blocked.is_empty() => Some(Pick::Release(retry.blocked)),
            None => None,
        };
        if let Some(pick) = pick {
            return Ok(Choice {
                pick,
                deferrals: Vec::new(),
            });
        }
    }
    // A checks-only machine works one master blocker at a time; an active one takes them all.
    if state == MachineState::ChecksOnly && held::holds_one(conn, machine)? {
        return Ok(Choice::wait(HOLDS_ONE.to_owned()));
    }
    let snapshot = Snapshot::load(conn, now)?;
    // A worker holding a reservation for another machine is not idle.
    let waiting: HashSet<String> = snapshot.reserved.values().cloned().collect();
    let mut free = free.clone();
    free.idle_workers
        .retain(|worker| !waiting.contains(worker.session.as_str()));
    let history = history(conn, machine)?;
    let landed = landed_files(conn)?;
    let capacity = capacity::read(
        conn,
        machine,
        &history,
        &landed,
        now,
        &snapshot.requirements,
        Budget::new(free.pressure.as_ref(), free.admit_cores, now),
    )?;
    let fallback = (state == MachineState::ChecksOnly)
        .then(|| held::Fallback::load(conn, &settings, &snapshot.heard, &free, now))
        .transpose()?;
    let mut ready = snapshot.ready_tickets(conn, &history, &landed, now, fallback.as_ref())?;
    let mut waiting_for_queue = Vec::new();
    if paused == Paused::MasterOnly {
        if state == MachineState::Active
            && free
                .pressure
                .as_ref()
                .is_some_and(DispatchPressure::queue_backlogged)
        {
            waiting_for_queue.extend(ready.extract_if(.., |ticket| !held::holds_master(ticket)));
        } else {
            ready.retain(held::holds_master);
        }
    }
    if state == MachineState::ChecksOnly && ready.is_empty() {
        return Ok(Choice::wait(
            "no ticket holding master back needs this checks-only machine".to_owned(),
        ));
    }
    dispatch_ready(
        conn,
        &free,
        now,
        &settings,
        &snapshot,
        &capacity,
        (paused, ready, waiting_for_queue),
    )
}

// One choice from the ready tickets, read in one place: splitting it would pass the same dozen
// readings between functions.
#[allow(clippy::too_many_lines)]
fn dispatch_ready(
    conn: &Connection,
    free: &MachineFree,
    now: Timestamp,
    settings: &FleetSettings,
    snapshot: &Snapshot,
    capacity: &capacity::Capacity<'_>,
    (paused, mut ready, mut waiting_for_queue): (Paused, Vec<ReadyTicket>, Vec<ReadyTicket>),
) -> Result<Choice> {
    let machine = free.machine.as_str();
    let epic_order = dispatch_groups(snapshot, &mut ready);
    let improvements = improvements_due(conn, machine)?;
    let holds = provider_usage::held(conn, settings, now)?;
    let placement = placement::Placement::load(conn, free, settings, &holds, &mut ready, now)?;
    let free = &MachineFree {
        free_cores: dispatch::room(free, &capacity.cores),
        ..free.clone()
    };
    let room = free
        .room
        .as_ref()
        .map(|room| {
            let loads = mix::loads(conn, settings, &holds, room, now)?;
            let pending = mix::pending(conn, machine, now)?;
            Ok::<_, StoreError>((room, loads, pending))
        })
        .transpose()?;
    let last_files = if room.is_none() {
        last_files(conn, machine)?
    } else {
        Vec::new()
    };
    let continuations = pins::continuations(conn, &ready, free.name.as_deref().unwrap_or(machine))?;
    let candidate_for = |ticket: &ReadyTicket| {
        let (session, provider) = if let Some((room, loads, pending)) = &room {
            if !ticket
                .pins
                .admits_machine(free.name.as_deref().unwrap_or(machine))
            {
                return None;
            }
            let provider = mix::choose(loads, room, *pending, ticket).ok()?.to_owned();
            let continued = continuations
                .get(&ticket.id)
                .filter(|(_, app)| *app == provider);
            (continued.map(|(session, _)| session.clone()), provider)
        } else {
            let session = dispatch::pick_worker(free, ticket, &last_files, |worker| {
                usage::legacy_blocker(settings, &holds, worker, ticket).is_none()
            })?;
            let provider = free
                .idle_workers
                .iter()
                .find(|worker| worker.session == session)?;
            (Some(session), provider.app.clone())
        };
        Some(Candidate {
            ticket: ticket.id.clone(),
            kind: ticket.kind,
            session,
            provider: Some(provider),
            master_blocker: held::holds_master(ticket),
        })
    };
    let eligible = || dispatch::eligible_tickets(free, &ready, &epic_order, improvements);
    let candidates = eligible().filter_map(|ticket| Some((ticket, candidate_for(ticket)?)));
    let name = free.name.as_deref().unwrap_or(machine);
    let repair_can_start = |repair: &ReadyTicket| {
        candidate_for(repair).is_some() && capacity.budget.blocked(repair, name).is_none()
    };
    let chosen = capacity.choose(name, candidates, |ticket, candidate| {
        if let Some(reason) =
            held::defer_escalation(conn, paused, ticket, now, eligible, repair_can_start)?
        {
            return Ok(Some(reason));
        }
        placement.defer(
            conn,
            ticket,
            candidate.provider.as_deref(),
            now,
            &snapshot.requirements,
        )
    })?;
    let pick = match chosen {
        Some(Ok(candidate)) => Pick::New {
            machine: free.machine.clone(),
            cap: epic_cap(snapshot, &candidate.ticket),
            candidate,
        },
        Some(Err(reason)) => Pick::Wait(reason),
        // Only master blockers enter admission during a backlog. If none can be offered,
        // explain the pressure on the next ordinary ticket the machine could otherwise take.
        None => Pick::Wait(
            if waiting_for_queue.is_empty() {
                None
            } else {
                let order = dispatch_groups(snapshot, &mut waiting_for_queue);
                dispatch::eligible_tickets(free, &waiting_for_queue, &order, improvements)
                    .filter(|ticket| candidate_for(ticket).is_some())
                    .find_map(|ticket| capacity.budget.blocked(ticket, name))
            }
            .unwrap_or_else(|| {
                if let Some((room, loads, pending)) = &room {
                    dispatch::why_nothing_with_room(
                        free,
                        &ready,
                        &epic_order,
                        improvements,
                        |ticket| mix::choose(loads, room, *pending, ticket).err(),
                    )
                } else {
                    dispatch::next_for(free, &ready, &epic_order, improvements, &last_files)
                        .and_then(|handoff| {
                            usage::unavailable_reason(settings, &holds, free, &ready, &handoff)
                        })
                        .unwrap_or_else(|| dispatch::why_nothing(free, &ready, &epic_order))
                }
                .into()
            }),
        ),
    };
    Ok(Choice {
        pick,
        deferrals: placement.into_deferred(),
    })
}

/// The cap of the epic group of `ticket`, if it has one, with the group's tickets, so that the
/// write can check the epic is still under it.
fn epic_cap(snapshot: &Snapshot, ticket: &TicketId) -> Option<Cap> {
    let group = snapshot.group(ticket);
    let Group::Epic(epic) = &group else {
        return None;
    };
    let max_workers = snapshot.cap(epic)?;
    let members = snapshot
        .nodes
        .keys()
        .filter(|id| snapshot.group(id) == group)
        .map(|id| id.as_str().to_owned())
        .collect();
    Some(Cap {
        max_workers,
        members,
    })
}

fn dispatch_groups(snapshot: &Snapshot, ready: &mut Vec<ReadyTicket>) -> Vec<Group> {
    let demand = snapshot.demand(ready);
    // Improvements go ahead of the epic order and so skip the share, but not a group's
    // `--max-workers` cap.
    let full: BTreeSet<&Group> = demand
        .iter()
        .filter(|group| group.max_workers.is_some_and(|cap| group.held >= cap))
        .map(|group| &group.epic)
        .collect();
    ready.retain(|ticket| {
        held::holds_master(ticket)
            || ticket.kind != TicketKind::Improvement
            || !full.contains(&ticket.epic)
    });
    shares::epic_order(&demand)
}

/// Check live reservations and claims before deferring to a peer's heartbeat.
pub(super) fn peer_free_build_handoffs(
    conn: &Connection,
    machine: &str,
    now: Timestamp,
    pressure: &DispatchPressure,
    admit_cores: f64,
    requirements: &Requirements,
) -> Result<u32> {
    let worked = history(conn, machine)?;
    let landed = landed_files(conn)?;
    let held = capacity::read(
        conn,
        machine,
        &worked,
        &landed,
        now,
        requirements,
        Budget::new(Some(pressure), Some(admit_cores), now),
    )?;
    Ok(held.budget.free_build_handoffs())
}

/// Lane hand-offs can start ordinary work, so only an Active machine can continue a chain, and
/// no pause of every machine may hold.
pub(super) fn chain_machine(
    conn: &Connection,
    machine: &MachineId,
    now: Timestamp,
) -> Result<Option<String>> {
    let name = fleet::name_of(conn, machine.as_str())?.unwrap_or_else(|| machine.to_string());
    let active = fleet_settings::settings(conn)?.machine(&name).state == MachineState::Active;
    Ok((active && fleet::fleet_pause(conn, now)? == fleet::FleetPause::None).then_some(name))
}

/// The next ready ticket of the `lane:` chain `lane`, reserved for the session that finished
/// the previous one, or `None`. A chain's next ticket skips the dispatch order and the share,
/// but not a pause or the rules of which tickets are offered.
pub fn chain_next(
    conn: &Connection,
    lane: &str,
    machine: &MachineId,
    session: &SessionId,
    provider: Option<&str>,
    now: Timestamp,
    pressure: Option<&DispatchPressure>,
) -> Result<Option<Reservation>> {
    let Some(name) = chain_machine(conn, machine, now)? else {
        return Ok(None);
    };
    let snapshot = Snapshot::load(conn, now)?;
    let history = history(conn, machine.as_str())?;
    let landed = landed_files(conn)?;
    let ready = snapshot.ready_tickets(conn, &history, &landed, now, None)?;
    // A room-based claim records its provider even if the daemon has not yet
    // reported the session. Older claims may still need the heartbeat's worker row.
    let app = match provider {
        Some(provider) => provider.to_owned(),
        None => fleet::workers(conn, machine.as_str())?
            .into_iter()
            .find(|worker| worker.session == session.as_str())
            .map(|worker| worker.app)
            .unwrap_or_default(),
    };
    let Some(next) = dispatch::chain_next(lane, &ready) else {
        return Ok(None);
    };
    if !pins::allows_continuation(conn, next, machine, &name, &app)? {
        return Ok(None);
    }
    if mix::continuation_blocked(conn, machine.as_str(), &app, next, now)? {
        return Ok(None);
    }
    if capacity::read(
        conn,
        machine.as_str(),
        &history,
        &landed,
        now,
        &snapshot.requirements,
        Budget::new(pressure, None, now),
    )?
    .budget
    .blocked(next, &name)
    .is_some()
    {
        return Ok(None);
    }
    let candidate = Candidate {
        ticket: next.id.clone(),
        kind: next.kind,
        session: Some(session.clone()),
        provider: (!app.is_empty()).then_some(app),
        master_blocker: held::holds_master(next),
    };
    reserve(conn, machine, candidate, now).map(Some)
}

/// The parts of a ticket that place it in a group.
struct Node {
    parent: Option<TicketId>,
    workers: Option<u32>,
    source: Option<Source>,
    max_workers: Option<u32>,
    in_progress: bool,
}

/// Every ticket's place in the tree, the reservations and the chains of waiting tickets.
struct Snapshot {
    nodes: HashMap<TicketId, Node>,
    allocations: Allocations,
    /// Reserved tickets and the session each waits for.
    reserved: HashMap<String, String>,
    /// For each ticket, the live tickets that depend on it.
    dependents: HashMap<String, Vec<String>>,
    requirements: Requirements,
    tip_blockers: HashSet<String>,
    ready: Vec<TicketId>,
    landing_freeze: Option<ignite_core::protocol::emergency::Emergency>,
    parked_recovery: Option<TicketId>,
    /// The names, in lower case, of machines heard from within the fallback interval.
    heard: HashSet<String>,
    /// The names, in lower case, of machines that can land finished work pinned to them
    /// ([`pins::landers`]).
    landers: HashSet<String>,
    /// Each registered machine's operating system and check families, by its name in lower
    /// case ([`pins::machine_capabilities`]).
    machines: HashMap<String, (Os, Vec<String>)>,
}

impl Snapshot {
    fn load(conn: &Connection, now: Timestamp) -> Result<Snapshot> {
        // A meta-ticket's schedule is what asks for its copies to be worked, so one with no
        // allocation counts as an epic with an allocation of 1. Without that its copies, which
        // have a parent and so are not loose, would wait for an allocation nobody sets.
        let mut statement = conn.prepare(&format!(
            "SELECT id, parent, coalesce(workers, CASE type WHEN 'meta' THEN 1 END), max_workers,
             status, {SOURCE_FIELDS} FROM tickets"
        ))?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<u32>>(2)?,
                row.get::<_, Option<u32>>(3)?,
                row.get::<_, String>(4)?,
                allocation_source(row, 5)?,
            ))
        })?;
        let mut nodes = HashMap::new();
        let mut live = HashSet::new();
        for row in rows {
            let (id, parent, workers, max_workers, status, source) = row?;
            if status != "closed" {
                live.insert(id.clone());
            }
            nodes.insert(
                parse_id(&id)?,
                Node {
                    parent: parent.as_deref().map(parse_id).transpose()?,
                    workers,
                    source,
                    max_workers,
                    in_progress: status == "in_progress",
                },
            );
        }
        let reserved = conn
            .prepare("SELECT ticket, session FROM reservations WHERE expires_at > ?1")?
            .query_map([now.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut dependents: HashMap<String, Vec<String>> = HashMap::new();
        let waits = pairs(
            conn,
            "SELECT dst, src FROM edges WHERE kind IN ('blocks', 'conditional-blocks', 'waits-for')",
        )?;
        for (dst, src) in waits {
            if live.contains(&src) {
                dependents.entry(dst).or_default().push(src);
            }
        }
        let heard = pins::heard_machines(conn, now)?;
        let landers = pins::landers(conn, &heard)?;
        Ok(Snapshot {
            nodes,
            allocations: fleet_settings::settings(conn)?
                .allocations
                .unwrap_or_default(),
            reserved,
            dependents,
            requirements: Requirements::load(conn)?,
            tip_blockers: held::tip_blockers(conn)?,
            ready: releases::offerable(conn, tickets::ready(conn, now)?)?,
            landing_freeze: super::releasing::landing_freeze(conn, now)?,
            parked_recovery: crate::upkeep::freeze::parked_recovery(conn, now)?,
            heard,
            landers,
            machines: pins::machine_capabilities(conn)?,
        })
    }

    /// The cap on a group's workers: the smallest `max_workers` of the group's own ticket and
    /// all its ancestors, so a cap on an outer epic limits the epics inside it.
    fn cap(&self, id: &TicketId) -> Option<u32> {
        std::iter::once(id.clone())
            .chain(self.ancestors(id))
            .filter_map(|id| self.nodes.get(&id).and_then(|node| node.max_workers))
            .min()
    }

    /// The longest chain of live tickets waiting behind `id`.
    fn chain(&self, id: &str, memo: &mut HashMap<String, u32>, path: &mut HashSet<String>) -> u32 {
        if let Some(&known) = memo.get(id) {
            return known;
        }
        if !path.insert(id.to_owned()) {
            return 0;
        }
        let longest = self.dependents.get(id).map_or(0, |dependents| {
            dependents
                .iter()
                .map(|dependent| 1 + self.chain(dependent, memo, path))
                .max()
                .unwrap_or(0)
        });
        path.remove(id);
        memo.insert(id.to_owned(), longest);
        longest
    }

    /// The ready tickets nobody holds or has reserved that may be offered to some machine,
    /// leaving out epics and milestones, which are containers rather than work. Each carries
    /// its effective pins, which `ignite_core::dispatch` matches against the asking machine,
    /// and labels that include any `tier:` and `effort:` it inherits.
    fn ready_tickets(
        &self,
        conn: &Connection,
        history: &[Worked],
        landed: &[String],
        now: Timestamp,
        fallback: Option<&held::Fallback<'_>>,
    ) -> Result<Vec<ReadyTicket>> {
        let mut memo = HashMap::new();
        let mut ready = Vec::new();
        let triage_busy = flaky_triage::slot_taken(conn, now)?;
        for id in &self.ready {
            if self.reserved.contains_key(id.as_str()) {
                continue;
            }
            let Some(mut ticket) = tickets::load(conn, id.as_str())? else {
                continue;
            };
            pins::add_inherited_model_labels(conn, &mut ticket)?;
            if ticket.status != Status::Open
                || ticket.assignee.is_some()
                || (triage_busy && flaky_triage::is_batch(&ticket))
                || matches!(ticket.ticket_type, TicketType::Epic | TicketType::Milestone)
            {
                continue;
            }
            if self.requirements.is_regression(id.as_str())
                && regressions::passing(conn, &ticket)?.is_some()
            {
                continue;
            }
            let saved = allocation::saved_work(conn, &ticket)?;
            if self
                .parked(conn, &ticket, &self.group(id), saved, now)?
                .is_some()
            {
                continue;
            }
            let mut pins = pins::effective(conn, &ticket, &self.heard, now)?;
            pins::free_finished_landing(&mut pins, saved, &self.landers);
            let text = format!("{}\n{}", ticket.body, ticket.acceptance);
            let mut candidate = self.ready_ticket(ticket, pins, history, landed, &mut memo, now);
            candidate.saved_work = saved;
            let resolved = resolved_files(&candidate.files, landed);
            candidate.needs = self.requirements.needs(conn, id, &resolved, &text)?;
            if fallback.is_some_and(|fallback| !fallback.allows(&candidate)) {
                continue;
            }
            ready.push(candidate);
        }
        Ok(ready)
    }

    /// The ticket's ancestors, nearest first, stopping at a cycle.
    fn ancestors(&self, id: &TicketId) -> impl Iterator<Item = TicketId> + '_ {
        let mut seen = HashSet::new();
        let mut parent = self.nodes.get(id).and_then(|node| node.parent.clone());
        std::iter::from_fn(move || {
            let id = parent.take()?;
            if !seen.insert(id.clone()) {
                return None;
            }
            parent = self.nodes.get(&id).and_then(|node| node.parent.clone());
            Some(id)
        })
    }

    fn ready_ticket(
        &self,
        ticket: Ticket,
        pins: Pins,
        history: &[Worked],
        landed: &[String],
        memo: &mut HashMap<String, u32>,
        now: Timestamp,
    ) -> ReadyTicket {
        let text = format!("{}\n{}", ticket.body, ticket.acceptance);
        let mut files = named_implementation_files(&text, landed);
        files::add_check_files(
            &mut files,
            self.requirements
                .checks(&ticket)
                .iter()
                .map(CheckName::as_str),
        );
        let resolved = resolved_files(&files, landed);
        let regression = self.requirements.is_regression(ticket.id.as_str());
        // A ticket pinned to a machine can only run on that machine's operating system, so, as
        // with `needs_os`, a family that never runs there is left to tip verification rather
        // than required. Requiring it kept every ticket that named a macOS-only input, such as
        // the frame calibration, off a Linux machine it was pinned to, and off every other one.
        let pinned = (pins.machine.as_deref())
            .and_then(|machine| self.machines.get(&machine.to_ascii_lowercase()));
        // Only the ticket's own `needs_os` ties it to one system: a landing gate never asks for
        // a result from a system other than its machine's.
        let needs_os = ticket.needs_os;
        let os = needs_os.or_else(|| pinned.map(|(os, _)| *os));
        let mut required = self.requirements.for_ticket(&ticket, os, &resolved);
        if let Some((_, runs)) = pinned.filter(|_| !required.explicit) {
            pins::limit_to_pinned_machine(&mut required.families, runs);
        }
        let expected_cores = expected_cores(&ticket, &resolved, history, now);
        let needs_build_slot =
            self.requirements
                .needs_build_slot(&ticket, os, expected_cores, &resolved);
        let saving = ticket
            .saving
            .as_ref()
            .and_then(|Saving { unit, amount, .. }| Unit::parse(unit).map(|unit| (unit, *amount)));
        let kind = if regression {
            TicketKind::Regression
        } else if ticket.saving.is_some() {
            TicketKind::Improvement
        } else {
            TicketKind::Ordinary
        };
        let group = self.group(&ticket.id);
        let own = ticket.local_allocation();
        ReadyTicket {
            pins,
            needs_os,
            kind,
            holds_tip: self.tip_blockers.contains(ticket.id.as_str()),
            // The caller sets it from `allocation::saved_work`, which reads the records.
            saved_work: SavedWork::None,
            allocation: own.unwrap_or(shares::DEFAULT_TICKET_ALLOCATION),
            inherited_weight: own.is_none().then(|| {
                self.allocation(&group)
                    .unwrap_or(shares::DEFAULT_GENERAL_ALLOCATION)
            }),
            epic: group,
            chain: self.chain(ticket.id.as_str(), memo, &mut HashSet::new()),
            created_at: ticket.created_at,
            expected_cores,
            needs_build_slot,
            families: required.families,
            explicit_families: required.explicit,
            files,
            saved_files: saved_files(&ticket),
            saving,
            labels: ticket.labels,
            id: ticket.id,
            // The caller sets it from `Requirements::needs`, which reads the labels.
            needs: Vec::new(),
        }
    }
}

/// The paths a release recorded as changed on the ticket's saved branch ([`super::SAVED_FILES`]).
fn saved_files(ticket: &Ticket) -> Vec<String> {
    ticket
        .metadata
        .get(super::SAVED_FILES)
        .and_then(serde_json::Value::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(|file| file.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The ticket `id` as dispatch sees it when it could offer it to `machine`, or `None` when it
/// would offer it to no machine now: it is not open and ready, someone holds it or has reserved
/// it, it is set aside, or it is an epic or milestone. Unlike dispatch, it ignores whether the
/// ticket's group is under its share of workers.
pub(super) fn ready_one(
    conn: &Connection,
    id: &TicketId,
    machine: &str,
    now: Timestamp,
) -> Result<Option<ReadyTicket>> {
    let mut snapshot = Snapshot::load(conn, now)?;
    snapshot.ready.retain(|ready| ready == id);
    let history = history(conn, machine)?;
    let landed = landed_files(conn)?;
    Ok(snapshot
        .ready_tickets(conn, &history, &landed, now, None)?
        .pop())
}

/// Ready, unreserved tickets in queue order as dispatch sees them for the cloud pseudo-machine,
/// ignoring worker-share limits and provider fleet shares.
pub(super) fn ready_for_cloud(
    conn: &Connection,
    machine: &str,
    now: Timestamp,
) -> Result<Vec<ReadyTicket>> {
    let snapshot = Snapshot::load(conn, now)?;
    let history = history(conn, machine)?;
    let landed = landed_files(conn)?;
    let mut ready = snapshot.ready_tickets(conn, &history, &landed, now, None)?;
    let epic_order = dispatch_groups(&snapshot, &mut ready);
    let improvements = improvements_due(conn, machine)?;
    Ok(dispatch::order(&ready, &epic_order, improvements)
        .into_iter()
        .map(|(ticket, _)| ticket.clone())
        .collect())
}

/// A ticket's expected cores ([`admission::expected_cores`]) from the planner's figure, the
/// areas of `files`, the files it names, and the machine's `history`.
fn expected_cores(ticket: &Ticket, files: &[String], history: &[Worked], now: Timestamp) -> f64 {
    admission::expected_cores(ticket.cores, &areas(files), history, now)
}

/// The repository paths that every landed ticket touched, without repeats, standing in for the
/// list of tracked files that the hub cannot read.
fn landed_files(conn: &Connection) -> Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT landed FROM tickets WHERE landed IS NOT NULL")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut files = BTreeSet::new();
    for row in rows {
        if let Ok(work) = serde_json::from_str::<LandedWork>(&row?) {
            files.extend(work.files);
        }
    }
    Ok(files.into_iter().collect())
}

/// The machine's landed tickets, as history for expected cores: the areas of the files they
/// touched, the CPU their records used and the minutes from claim to landing.
fn history(conn: &Connection, machine: &str) -> Result<Vec<Worked>> {
    let mut statement = conn.prepare(
        "SELECT landed, claimed_at, landed_at,
           (SELECT COALESCE(SUM(cpu_s), 0) FROM records WHERE records.ticket = tickets.id)
         FROM tickets
         WHERE machine = ?1 AND landed_at IS NOT NULL AND claimed_at IS NOT NULL",
    )?;
    let rows = statement.query_map([machine], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, f64>(3)?,
        ))
    })?;
    let mut history = Vec::new();
    for row in rows {
        let (landed, claimed_at, landed_at, cpu_s) = row?;
        let work: Option<LandedWork> = landed.and_then(|text| serde_json::from_str(&text).ok());
        let (Ok(claimed_at), Ok(landed_at)) = (
            claimed_at.parse::<Timestamp>(),
            landed_at.parse::<Timestamp>(),
        ) else {
            continue;
        };
        history.push(Worked {
            landed_at,
            areas: areas(&work.map(|w| w.files).unwrap_or_default()),
            core_minutes: cpu_s / 60.0,
            minutes: landed_at.seconds_since(claimed_at) / 60.0,
        });
    }
    Ok(history)
}

/// Each worker's last ticket's files, as its machine last reported them.
fn last_files(conn: &Connection, machine: &str) -> Result<Vec<(SessionId, Vec<String>)>> {
    let mut last = Vec::new();
    for worker in fleet::workers(conn, machine)? {
        let (Ok(session), Ok(files)) = (
            worker.session.parse::<SessionId>(),
            serde_json::from_str::<Vec<String>>(&worker.files),
        ) else {
            continue;
        };
        last.push((session, files));
    }
    Ok(last)
}

fn pairs(conn: &Connection, sql: &str) -> Result<Vec<(String, String)>> {
    let mut statement = conn.prepare(sql)?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(rows)
}

fn parse_id(id: &str) -> Result<TicketId> {
    id.parse()
        .map_err(|_| StoreError::Invalid(format!("bad ticket ID {id}")))
}
