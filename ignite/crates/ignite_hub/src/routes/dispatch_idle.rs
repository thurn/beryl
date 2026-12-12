//! Active, reporting fleet machines that still have capacity to take more ordinary tickets
//! after every currently offered ready ticket has been handed out.
//!
//! Uses the same snapshot, live claims, reservations, provider holds, build budget and dispatch
//! order as [`super::available`] and `POST /next`, while also reading the newest heartbeat
//! [`CapacityReport`] and [`MachineSnapshot`] so a machine that stopped asking for work (for
//! example because it ran out of trees, started draining or hit a queue backlog) is not mistaken
//! for idle.

use std::collections::{BTreeMap, HashSet};

use rusqlite::Connection;

use ignite_core::admission;
use ignite_core::capacity::CapacityReport;
use ignite_core::config::Os;
use ignite_core::dispatch::{self, ReadyTicket, SavedWork, TicketKind};
use ignite_core::dispatch_pressure::{
    BUILD_QUEUE_RECOVERY_WAIT, BUILD_QUEUE_WAIT, Budget, DispatchPressure,
};
use ignite_core::fleet::{FleetSettings, MachineState};
use ignite_core::ids::{MachineId, TicketId};
use ignite_core::mix::ProviderLoad;
use ignite_core::pins::Pins;
use ignite_core::plan_usage::Hold;
use ignite_core::protocol::hub::{MachineFree, Room};
use ignite_core::protocol::machine_state::{MachineSnapshot, StartBlock};
use ignite_core::shares::Group;
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::{
    capacity as reports, fleet, fleet_settings, machine_asks, machine_snapshots, rows::Machine,
};

use super::super::super::{mix, usage};
use super::super::held::{self, Paused};
use super::super::{Snapshot, capacity, history, improvements_due, landed_files};
use super::Seat;

/// Active, reporting machines (sorted by name) that could take at least one more ordinary ticket
/// after all currently waiting eligible tickets are handed out.
pub fn idle_machines(
    conn: &Connection,
    now: Timestamp,
    max_age_seconds: f64,
) -> Result<Vec<String>> {
    if fleet::fleet_pause(conn, now)? != fleet::FleetPause::None {
        return Ok(Vec::new());
    }
    let mut machines = fleet::machines(conn)?;
    machines.sort_by(|a, b| a.name.cmp(&b.name));
    let reporting: Vec<Machine> = machines
        .into_iter()
        .filter(|machine| {
            Timestamp::parse(&machine.last_seen)
                .is_ok_and(|seen| now.seconds_since(seen) <= max_age_seconds)
        })
        .collect();
    if reporting.is_empty() {
        return Ok(Vec::new());
    }

    let settings = fleet_settings::settings(conn)?;
    if !reporting
        .iter()
        .any(|machine| settings.machine(&machine.name).state == MachineState::Active)
    {
        return Ok(Vec::new());
    }

    let snapshot = Snapshot::load(conn, now)?;
    let landed = landed_files(conn)?;
    let holds = usage::holds(conn, now)?;
    let reserved_sessions: HashSet<String> = snapshot.reserved.values().cloned().collect();
    let mut frees = Vec::new();
    for machine in &reporting {
        let Some(free) = latest_free(
            conn,
            machine,
            &snapshot,
            &reserved_sessions,
            now,
            max_age_seconds,
        )?
        else {
            continue;
        };
        frees.push((machine, free));
    }
    if frees.is_empty() {
        return Ok(Vec::new());
    }

    let mut seats = Vec::new();
    let mut improvements = None;
    for (machine, free_ref) in &frees {
        if improvements.is_none() {
            improvements = improvements_due(conn, &machine.id)?;
        }
        seats.push(build_seat(
            conn, machine, free_ref, &snapshot, &landed, &settings, &holds, now,
        )?);
    }

    let _ = super::waiting(
        conn,
        &snapshot,
        &landed,
        now,
        (&mut seats, &[]),
        improvements,
    )?;

    let probe = ordinary_probe(now);
    let mut idle: Vec<String> = seats
        .iter()
        .filter(|seat| can_take_more(seat, &probe))
        .map(|seat| seat.name.clone())
        .collect();
    idle.sort();
    Ok(idle)
}

#[allow(clippy::too_many_arguments)]
fn build_seat<'a>(
    conn: &Connection,
    machine: &Machine,
    free_ref: &'a MachineFree,
    snapshot: &Snapshot,
    landed: &[String],
    settings: &'a FleetSettings,
    holds: &'a BTreeMap<String, Vec<Hold>>,
    now: Timestamp,
) -> Result<Seat<'a>> {
    let mut free = free_ref.clone();
    let state = settings.machine(&machine.name).state;
    let paused = held::paused(conn, &free, state, now)?;
    let holds_one = state == MachineState::ChecksOnly && held::holds_one(conn, &machine.id)?;
    if paused == Paused::Everything || holds_one {
        free.idle_workers.clear();
    }
    let pressure = free_ref.pressure.as_ref();
    let worked = history(conn, &machine.id)?;
    let held_now = capacity::read(
        conn,
        &machine.id,
        &worked,
        landed,
        now,
        &snapshot.requirements,
        Budget::new(pressure, free.admit_cores, now),
    )?;
    free.free_cores = dispatch::room(&free, &held_now.cores);
    let mut master_reason = super::master_reason(paused, state, pressure);
    if holds_one {
        master_reason += ", and it already works one, so its idle workers wait";
    }
    free.master_only |= paused == Paused::MasterOnly;
    let pending = free
        .room
        .as_ref()
        .map_or(Ok(0), |_| mix::pending(conn, &machine.id, now))?;
    let checks_only = state == MachineState::ChecksOnly;
    let fallback = checks_only
        .then(|| held::Fallback::load(conn, settings, &snapshot.heard, &free, now))
        .transpose()?;
    let ready = snapshot.ready_tickets(conn, &worked, landed, now, fallback.as_ref())?;
    let providers = free
        .room
        .as_ref()
        .map(|room| mix::loads(conn, settings, holds, room, now))
        .transpose()?
        .unwrap_or_default();
    Ok(Seat {
        name: machine.name.clone(),
        start: free.clone(),
        free,
        ready: ready.into_iter().map(|t| (t.id.clone(), t)).collect(),
        start_budget: held_now.budget.clone(),
        budget: held_now.budget,
        taken: 0,
        pending,
        providers,
        stopped: paused == Paused::Everything || holds_one,
        master_reason,
        checks_only,
        settings,
        holds,
    })
}

/// The freshest [`MachineFree`] for `machine`, merging its newest `CapacityReport`,
/// `MachineSnapshot` and `POST /next` ask within `max_age_seconds`.
fn latest_free(
    conn: &Connection,
    machine: &Machine,
    snapshot: &Snapshot,
    reserved_sessions: &HashSet<String>,
    now: Timestamp,
    max_age_seconds: f64,
) -> Result<Option<MachineFree>> {
    let (os, families) = fleet::parse_dispatch_capabilities(&machine.os, &machine.families)?;
    let cap = reports::for_machine(conn, &machine.id, now)?
        .filter(|(at, _)| now.seconds_since(*at) <= max_age_seconds);
    let ask = machine_asks::latest(conn, &machine.id)?
        .filter(|ask| now.seconds_since(ask.at) <= max_age_seconds);
    let latest_snap = machine_snapshots::latest(conn, &machine.id)?
        .filter(|snap| now.seconds_since(snap.at) <= max_age_seconds);

    let (source_at, mut free) = match (cap, ask) {
        (Some((cap_at, report)), ask) if ask.as_ref().is_none_or(|ask| cap_at >= ask.at) => {
            let Some(free) = free_from_capacity(
                machine,
                &report,
                ask.as_ref().and_then(|ask| ask.free.pressure.as_ref()),
                latest_snap.as_ref(),
                os,
                families,
            ) else {
                return Ok(None);
            };
            (cap_at, free)
        }
        (_, Some(ask)) => {
            let mut free = ask.free;
            if free.room.is_none() {
                let idle_sessions = live_idle_sessions(conn, &machine.id, reserved_sessions)?;
                free.idle_workers
                    .retain(|worker| idle_sessions.contains(worker.session.as_str()));
            }
            if ask.nothing.is_none() && ticket_held_on(conn, &machine.id, &ask.answer, now)? {
                free.free_ticket_trees = free.free_ticket_trees.saturating_sub(1);
            }
            free.os = os;
            free.families = families;
            (ask.at, free)
        }
        (Some((cap_at, report)), None) => {
            let Some(free) =
                free_from_capacity(machine, &report, None, latest_snap.as_ref(), os, families)
            else {
                return Ok(None);
            };
            (cap_at, free)
        }
        (None, None) => return Ok(None),
    };

    if latest_snap
        .as_ref()
        .is_some_and(|snap| snap.at >= source_at && snap_blocks_ordinary(snap))
    {
        free.master_only = true;
    }
    free.name = Some(machine.name.clone());
    free.offers = snapshot.requirements.routing.offers(&machine.name);
    Ok(Some(free))
}

fn free_from_capacity(
    machine: &Machine,
    report: &CapacityReport,
    ask_pressure: Option<&DispatchPressure>,
    snap: Option<&MachineSnapshot>,
    os: Os,
    families: Vec<String>,
) -> Option<MachineFree> {
    let id = MachineId::new(machine.id.as_str()).ok()?;
    let providers = mix::offers(report);
    let room = Room {
        start: report.worker_room,
        providers,
        memory_pressed: report.memory_pressed,
    };
    let free_ticket_trees = if report.worker_room == 0 {
        0
    } else {
        u32::try_from(report.free_trees.len())
            .unwrap_or(u32::MAX)
            .max(report.worker_room)
    };
    let (build_slots, build_slots_free) = match report.build_space {
        Some(space) => (space.slots, space.free),
        None => ask_pressure.map_or((0, 0), |pressure| {
            (pressure.build_slots, pressure.build_slots_free)
        }),
    };
    let pressure = DispatchPressure {
        build_slots,
        build_slots_free,
        shared_cores: Some(report.admit_cores.max(0.0).round() as u32),
        free_gb: report.free_disk_gb,
        slot_holders: report.slot_holders.clone(),
        recovery_seconds: 0,
        queue_seconds: report.queue_seconds.max(0.0).round() as u32,
        cpu_percent: snap.and_then(|snap| snap.cpu_percent),
        outputs: report.outputs.clone(),
        free_trees: report.free_trees.clone(),
        leased: report.leased_trees.clone(),
    };
    Some(MachineFree {
        machine: id,
        os,
        idle_workers: Vec::new(),
        free_ticket_trees,
        free_cores: report.free_cores,
        admit_cores: Some(report.admit_cores),
        pressure: Some(pressure),
        families,
        name: Some(machine.name.clone()),
        justiciar_only: false,
        master_only: false,
        explain: false,
        room: Some(room),
        offers: None,
        cloud: false,
        refuse_paths: Vec::new(),
    })
}

fn live_idle_sessions(
    conn: &Connection,
    machine: &str,
    reserved_sessions: &HashSet<String>,
) -> Result<HashSet<String>> {
    Ok(fleet::workers(conn, machine)?
        .into_iter()
        .filter(|worker| {
            worker.role == "worker"
                && worker.state == "idle"
                && worker.ticket.is_none()
                && !reserved_sessions.contains(&worker.session)
        })
        .map(|worker| worker.session)
        .collect())
}

/// Whether `ticket` is currently reserved or in progress on `machine`.
fn ticket_held_on(conn: &Connection, machine: &str, ticket: &str, now: Timestamp) -> Result<bool> {
    let held: bool = conn.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM tickets
             WHERE id = ?1 AND machine = ?2 AND status = 'in_progress'
         ) OR EXISTS (
             SELECT 1 FROM reservations
             WHERE ticket = ?1 AND machine = ?2 AND expires_at > ?3
         )",
        (ticket, machine, now.to_string()),
        |row| row.get(0),
    )?;
    Ok(held)
}

/// Snapshot blocks that are not carried in [`CapacityReport`], such as draining, a shared check
/// failure or a build-queue recovery timer.
fn snap_blocks_ordinary(snap: &MachineSnapshot) -> bool {
    match snap.start_block {
        Some(
            StartBlock::Draining
            | StartBlock::SharedFailure
            | StartBlock::Emergency
            | StartBlock::Paused,
        ) => true,
        Some(StartBlock::Pacing) => snap.start_reason.as_deref().is_some_and(|reason| {
            reason.contains(BUILD_QUEUE_WAIT) || reason.contains(BUILD_QUEUE_RECOVERY_WAIT)
        }),
        _ => false,
    }
}

/// A synthetic ordinary build ticket used to test whether a seat can admit one more ticket.
fn ordinary_probe(now: Timestamp) -> ReadyTicket {
    ReadyTicket {
        id: TicketId::new("T-PROBE").expect("valid synthetic ticket ID"),
        kind: TicketKind::Ordinary,
        holds_tip: false,
        saved_work: SavedWork::None,
        epic: Group::General,
        allocation: 1,
        inherited_weight: None,
        chain: 0,
        created_at: now,
        labels: Vec::new(),
        expected_cores: admission::DEFAULT_CORES,
        needs_build_slot: true,
        families: Vec::new(),
        explicit_families: false,
        files: Vec::new(),
        saved_files: Vec::new(),
        saving: None,
        pins: Pins::default(),
        needs_os: None,
        needs: Vec::new(),
    }
}

/// Whether an active seat still has capacity to take another ordinary ticket right now.
fn can_take_more(seat: &Seat<'_>, probe: &ReadyTicket) -> bool {
    if seat.checks_only || seat.stopped || seat.free.master_only || seat.free.justiciar_only {
        return false;
    }
    if seat.free.free_ticket_trees == 0 {
        return false;
    }
    if !admission::fits(seat.free.free_cores, probe.expected_cores) {
        return false;
    }
    if seat.free.pressure.is_some() && seat.budget.blocked(probe, &seat.name).is_some() {
        return false;
    }
    if let Some(room) = &seat.free.room {
        !room.memory_pressed
            && seat.pending + seat.taken < room.start
            && has_usable_provider(&seat.providers, room)
    } else {
        seat.free
            .idle_workers
            .iter()
            .any(|worker| usage::legacy_blocker(seat.settings, seat.holds, worker, probe).is_none())
    }
}

/// Whether at least one offered provider can run an unpinned ticket on at least one tier.
fn has_usable_provider(loads: &[ProviderLoad], room: &Room) -> bool {
    if room.providers.is_empty() {
        return false;
    }
    if ignite_core::mix::choose(loads, &room.providers, None, None).is_ok() {
        return true;
    }
    room.providers.iter().any(|offer| {
        offer.tiers.iter().any(|tier| {
            ignite_core::mix::choose(loads, &room.providers, Some(tier.as_str()), None).is_ok()
        })
    })
}
