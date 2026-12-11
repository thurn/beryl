//! Observe the next hand-off without reserving a ticket or updating the dispatch queue.

use ignite_core::dispatch::{self, ReadyTicket};
use ignite_core::dispatch_pressure::{Budget, HandoffWait};
use ignite_core::fleet::MachineState;
use ignite_core::protocol::hub::{Heartbeat, MachineFree, ProviderOffer, Room};
use ignite_core::protocol::machine_state::{
    MachineSample, MachineSnapshot, PROVIDER_WAIT, StartBlock,
};
use ignite_core::time::Timestamp;
use ignite_store::hub::{emergency, machine_asks, machine_snapshots};
use ignite_store::{Result, StoreError};
use rusqlite::Connection;

use super::{
    Snapshot, capacity, dispatch_groups, fleet, fleet_settings, held, history, improvements_due,
    landed_files, mix, provider_usage,
};

pub(in crate::routes::dispatch) fn record(
    conn: &mut Connection,
    beat: &Heartbeat,
    sample: &MachineSample,
    now: Timestamp,
) -> Result<()> {
    let mut snapshot = MachineSnapshot {
        at: now,
        free_disk_gib: sample.pressure.free_gb,
        reclaimable: sample.reclaimable,
        last_disk_cleanup_at: sample.last_disk_cleanup_at,
        next_ticket: None,
        next_ticket_disk_gib: None,
        start_block: None,
        start_reason: None,
        cpu_percent: sample.cpu_percent,
        queued_cores: sample.queued_cores,
        swap_used_mb: sample.swap_used_mb,
        idle_workers: sample.idle_workers,
        working_workers: 0,
        stalled_workers: 0,
        down_workers: 0,
        ready_tickets: 0,
        active_memory_pressure: sample.active_memory_pressure,
        fseventsd_rss_mib: sample.fseventsd_rss_mib,
        state_free_bytes: sample.state_free_bytes,
    };
    // Keep the queue and capacity reads consistent. Release the read snapshot before writing
    // so a dispatch on another connection cannot prevent upgrading this transaction.
    let tx = conn.unchecked_transaction()?;
    project_next_start(&tx, beat, sample, &mut snapshot)?;
    tx.commit()?;
    for worker in &beat.workers {
        match worker.state.as_str() {
            "working" | "reserved" => snapshot.working_workers += 1,
            "stalled" => snapshot.stalled_workers += 1,
            "down" => snapshot.down_workers += 1,
            _ => {}
        }
    }
    machine_snapshots::record(
        conn,
        beat.machine.as_str(),
        &snapshot,
        beat.capacity.as_ref(),
    )
}

fn project_next_start(
    conn: &Connection,
    beat: &Heartbeat,
    sample: &MachineSample,
    result: &mut MachineSnapshot,
) -> Result<()> {
    let now = result.at;
    let machine = beat.machine.as_str();
    let (name, os, families) = fleet::dispatch_capabilities(conn, machine)?
        .ok_or_else(|| StoreError::Invalid(format!("unknown machine {machine}")))?;
    let settings = fleet_settings::settings(conn)?;
    let state = settings.machine(&name).state;
    let pause = pause_block(conn, state, sample, now)?;
    if let Some((block, reason)) = &pause {
        result.start_block = Some(*block);
        result.start_reason = Some(reason.clone());
    }
    let room = providers_run(conn, machine, &sample.room)?;
    if room.providers.is_empty() {
        if pause.is_none() {
            result.start_block = Some(StartBlock::Workers);
            result.start_reason = Some(format!("Every ticket {PROVIDER_WAIT}: it offers none"));
        }
        return Ok(());
    }

    let mut free = machine_free(beat, sample, os, families, name);
    let queue = Snapshot::load(conn, now)?;
    free.offers = queue
        .requirements
        .routing
        .offers(free.name.as_deref().unwrap_or(machine));
    let history = history(conn, machine)?;
    let landed = landed_files(conn)?;
    let capacity = capacity::read(
        conn,
        machine,
        &history,
        &landed,
        now,
        &queue.requirements,
        Budget::new(Some(&sample.pressure), free.admit_cores, now),
    )?;
    free.free_cores = dispatch::room(&free, &capacity.cores);
    let fallback = (state == MachineState::ChecksOnly)
        .then(|| held::Fallback::load(conn, &settings, &queue.heard, &free, now))
        .transpose()?;
    let mut ready = queue.ready_tickets(conn, &history, &landed, now, fallback.as_ref())?;
    let order = dispatch_groups(&queue, &mut ready);
    let holds = provider_usage::held(conn, &settings, now)?;
    let loads = mix::loads(conn, &settings, &holds, &room, now)?;
    let pending = mix::pending(conn, machine, now)?;
    let holds_one = held::holds_one(conn, machine)?;
    let choose = |ticket: &ReadyTicket, offered: &[ProviderOffer]| {
        ignite_core::mix::choose(
            &loads,
            offered,
            dispatch::label(&ticket.labels, "tier:"),
            ticket.pins.provider.as_deref(),
        )
        .map(|_| ())
    };
    let mut no_provider = None;
    let candidates = dispatch::order(&ready, &order, improvements_due(conn, machine)?)
        .into_iter()
        .map(|(ticket, _)| ticket)
        .filter(|ticket| {
            dispatch::platform_fits(&free, ticket)
                && ticket
                    .pins
                    .admits_machine(free.name.as_deref().unwrap_or(machine))
        })
        .filter(|ticket| {
            // A ticket counts when a provider the machine runs could take it, even one the daemon
            // does not offer this minute. Usage holds and provider settings still leave it out.
            let fits = choose(ticket, &room.providers);
            if let Err(reason) = &fits {
                no_provider
                    .get_or_insert_with(|| format!("No provider can take {}: {reason}", ticket.id));
            }
            fits.is_ok()
        });
    let budget = &capacity.budget;
    let mut next = None;
    for ticket in candidates {
        result.ready_tickets += 1;
        if matches!(next, Some((_, None))) {
            continue;
        }
        let block = pause.clone().or_else(|| {
            let waits = ticket_block(&free, sample, ticket, budget, state, pending, holds_one);
            provider_block(
                ticket,
                &sample.room,
                |offered| choose(ticket, offered),
                waits,
            )
        });
        if next.is_none() || block.is_none() {
            next = Some((ticket, block));
        }
    }
    record_next(result, next, no_provider);
    Ok(())
}

/// Records the next ticket and its block. With no ticket to name, a provider that could take no
/// ticket is the reason, unless the machine is paused.
fn record_next(
    result: &mut MachineSnapshot,
    next: Option<(&ReadyTicket, Option<(StartBlock, String)>)>,
    no_provider: Option<String>,
) {
    if let Some((ticket, block)) = next {
        result.next_ticket = Some(ticket.id.clone());
        if let Some((block, reason)) = block {
            result.start_block = Some(block);
            result.start_reason = Some(reason);
        }
    } else if result.start_reason.is_none()
        && let Some(reason) = no_provider
    {
        result.start_block = Some(StartBlock::Workers);
        result.start_reason = Some(reason);
    }
}

/// The providers the machine runs: those its daemon offers now, then those it offered in its
/// latest `POST /next` and does not offer now.
///
/// A daemon offers a provider only after the provider's probe has passed since the daemon
/// started, and while the provider is on no CLI hold or recent refusal. Every daemon restart
/// therefore leaves the heartbeat's room empty for a few minutes. Before this fallback the
/// snapshot then said "No eligible ticket" while dozens of tickets waited for the machine. A
/// daemon asks only while it offers a provider, so its latest ask names the providers it runs, as
/// the `available` page reads them.
fn providers_run(conn: &Connection, machine: &str, now: &Room) -> Result<Room> {
    let mut room = now.clone();
    let asked = machine_asks::latest(conn, machine)?
        .and_then(|ask| ask.free.room)
        .map(|asked| asked.providers)
        .unwrap_or_default();
    for offer in asked {
        if !room.providers.iter().any(|known| known.name == offer.name) {
            room.providers.push(offer);
        }
    }
    Ok(room)
}

/// `waits`, the ticket's other start block, preceded by a provider block when no provider the
/// daemon offers now can take the ticket.
fn provider_block(
    ticket: &ReadyTicket,
    now: &Room,
    choose: impl Fn(&[ProviderOffer]) -> std::result::Result<(), String>,
    waits: Option<(StartBlock, String)>,
) -> Option<(StartBlock, String)> {
    let detail = if now.providers.is_empty() {
        "it offers none, as after a restart until a probe passes".to_owned()
    } else {
        match choose(&now.providers) {
            Ok(()) => return waits,
            Err(reason) => reason,
        }
    };
    let mut reason = format!("{} {PROVIDER_WAIT}: {detail}", ticket.id);
    if let Some((_, more)) = waits {
        let prefix = format!("{} ", ticket.id);
        reason.push_str(" · ");
        reason.push_str(more.strip_prefix(&prefix).unwrap_or(&more));
    }
    Some((StartBlock::Workers, reason))
}

/// What the machine has free, as dispatch would see it in an ask carrying this heartbeat's sample.
fn machine_free(
    beat: &Heartbeat,
    sample: &MachineSample,
    os: ignite_core::config::Os,
    families: Vec<String>,
    name: String,
) -> MachineFree {
    MachineFree {
        machine: beat.machine.clone(),
        os,
        idle_workers: Vec::new(),
        free_ticket_trees: sample.free_ticket_trees,
        free_cores: 0.0,
        admit_cores: Some(f64::from(sample.admit_cores)),
        pressure: None,
        families,
        name: Some(name),
        justiciar_only: false,
        master_only: false,
        explain: false,
        room: None,
        offers: None,
        cloud: false,
        refuse_paths: Vec::new(),
    }
}

fn pause_block(
    conn: &Connection,
    state: MachineState,
    sample: &MachineSample,
    now: Timestamp,
) -> Result<Option<(StartBlock, String)>> {
    if let Some(emergency) = emergency::dispatch_hold(conn, now)? {
        return Ok(Some((
            StartBlock::Emergency,
            format!("Emergency {}", emergency.ticket),
        )));
    }
    if state == MachineState::Off || fleet::paused_everywhere(conn, now)? {
        let reason = if state == MachineState::Off {
            "This machine is off"
        } else {
            "Hand-offs are paused across the fleet"
        };
        return Ok(Some((StartBlock::Paused, reason.to_owned())));
    }
    Ok(sample.draining.then(|| {
        (
            StartBlock::Draining,
            "Waiting for running commands before a restart".to_owned(),
        )
    }))
}

fn ticket_block(
    free: &MachineFree,
    sample: &MachineSample,
    ticket: &ReadyTicket,
    budget: &Budget<'_>,
    state: MachineState,
    pending: u32,
    holds_one: bool,
) -> Option<(StartBlock, String)> {
    let master_blocker = held::holds_master(ticket);
    let backlog = sample.pressure.queue_backlogged();
    let fallback = state == MachineState::ChecksOnly;
    let pressure_block = || {
        budget
            .blocked(
                ticket,
                free.name.as_deref().unwrap_or(free.machine.as_str()),
            )
            .and_then(|HandoffWait { block, reason }| block.map(|block| (block, reason)))
    };
    // Only a checks-only machine limits itself to one ticket holding master back.
    let one_at_a_time = holds_one && fallback;
    if (backlog || fallback || sample.shared_failure.is_some())
        && (one_at_a_time || !master_blocker)
    {
        return if let Some(reason) = &sample.shared_failure {
            Some((StartBlock::SharedFailure, reason.clone()))
        } else if backlog && !master_blocker {
            pressure_block()
        } else if backlog {
            Some((
                StartBlock::Pacing,
                format!("{} {}", ticket.id, sample.pressure.backlog_reason()),
            ))
        } else {
            Some((
                StartBlock::Paused,
                "Checks-only mode allows one ticket holding master back".to_owned(),
            ))
        };
    }
    if free.free_ticket_trees == 0 {
        return Some((StartBlock::Trees, "No ticket tree is free".to_owned()));
    }
    if sample.room.memory_pressed {
        return Some((
            StartBlock::Memory,
            "Memory pressure prevents new workers".to_owned(),
        ));
    }
    if pending >= sample.room.start && !master_blocker {
        return Some((
            StartBlock::Workers,
            "No room to start another worker".to_owned(),
        ));
    }
    if !dispatch::cores_fit(free, ticket) {
        return Some((
            StartBlock::Cores,
            format!(
                "Needs {:.1} cores, {:.1} free",
                ticket.expected_cores,
                free.free_cores.max(0.0)
            ),
        ));
    }
    pressure_block()
}
