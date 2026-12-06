//! `POST /landing/move`: whether a pool worker's landing should move to a much faster machine
//! (see `ignite_core::protocol::hub::landing_move`).
//!
//! The landing moves when a machine at least twice as fast as the asker can take it now: it is
//! active and reported in the last minute without memory pressure, has worker room and a free
//! build slot, runs the operating system the ticket needs and every check family the branch's
//! files require, and offers a provider for the ticket's tier. A ticket pinned to a provider,
//! a `lane:` ticket that continues in one session, and any landing while a
//! landings-only freeze is in force stay where they are. When the landing moves, the ticket's
//! metadata records it under [`LANDING_MOVED`], so the worker's release that follows is not
//! counted and leaves a landing retry (see `dispatch_releases.rs`). When it stays, the reply
//! says why: `stays` for a landing that may not move at all, and `passed_over` with the first
//! condition each other machine failed, so that `ignite land` can print it.

use std::collections::BTreeMap;

use rusqlite::{Connection, TransactionBehavior};
use serde_json::{Value, json};

use ignite_core::config::Os;
use ignite_core::dispatch::{self, RequiredFamily};
use ignite_core::fleet::MachineState;
use ignite_core::machine_speed::{LANDING_FASTER_BY as FASTER_BY, Speed};
use ignite_core::mix;
use ignite_core::protocol::hub::landing_move::{
    LandingMove, LandingMoveReply, MoveTarget, PassedOver,
};
use ignite_core::protocol::tickets::{Operation, Status, Ticket};
use ignite_core::time::Timestamp;
use ignite_store::hub::{capacity, fleet, fleet_settings, machine_speeds, pins, provider_usage};

use super::families::Requirements;
use super::mix as dispatch_mix;
use super::releasing::landing_freeze;
use super::{Answer, Response, apply_in, load, sql_failure, store_failure};

/// The ticket metadata key that names the machine a landing moved away from.
pub(super) const LANDING_MOVED: &str = "landing_moved_from";

/// A machine with room to take the landing now, before its speed and platform are compared.
#[derive(Clone, Debug)]
pub(super) struct Peer {
    pub name: String,
    pub os: Os,
    pub families: Vec<String>,
    pub speed: Speed,
}

pub(super) fn route(conn: &mut Connection, ask: &LandingMove, now: Timestamp) -> Answer {
    let mut tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    let ticket = load(&tx, ask.ticket.as_str())?;
    let mut reply = LandingMoveReply::default();
    match kept_by(&tx, &ticket, ask, now).map_err(|e| store_failure(&e))? {
        Some(reason) => reply.stays = Some(reason),
        None => {
            (reply.to, reply.passed_over) =
                target(&tx, &ticket, ask, now).map_err(|e| store_failure(&e))?;
        }
    }
    if let Some(to) = &reply.to {
        let mut set_meta = BTreeMap::new();
        set_meta.insert(LANDING_MOVED.to_owned(), Value::from(ask.machine.as_str()));
        let ops = vec![
            Operation::Update {
                id: ticket.id.to_string(),
                set: None,
                add_labels: Vec::new(),
                remove_labels: Vec::new(),
                set_meta,
                unset_meta: Vec::new(),
            },
            Operation::Comment {
                id: ticket.id.to_string(),
                text: format!(
                    "Landing moved before its gate: {} runs checks at speed {} and the machine \
                     that held it at {}, and it had room.",
                    to.machine, to.speed, to.here
                ),
            },
        ];
        apply_in(&mut tx, ops, &ask.session, &ask.machine, now)?;
    }
    tx.commit().map_err(sql_failure)?;
    Ok(Response::json(200, &json!(reply)))
}

/// Why the ticket's landing may not leave the asking machine at all, or `None` when it may.
fn kept_by(
    conn: &Connection,
    ticket: &Ticket,
    ask: &LandingMove,
    now: Timestamp,
) -> ignite_store::Result<Option<String>> {
    let held_here = ticket.status == Status::InProgress
        && ticket.session.as_ref() == Some(&ask.session)
        && ticket.machine.as_ref() == Some(&ask.machine);
    if !held_here {
        return Ok(Some(format!(
            "{} does not hold {} on this machine",
            ask.session, ticket.id
        )));
    }
    if !ask.session.is_cli() {
        return Ok(Some("only a pool worker's landing moves".to_owned()));
    }
    if let Some(lane) = dispatch::label(&ticket.labels, "lane:") {
        return Ok(Some(format!(
            "the ticket continues lane {lane} in one session"
        )));
    }
    // A physical machine pin says where the work runs, and a worker that has reached its landing
    // has finished the work, so the pin does not keep the landing (see `free_finished_landing` in
    // `dispatch_pins.rs`). `machine:cloud` and provider pins still keep the landing.
    let pinned = pins::of(conn, ticket.id.as_str())?;
    if pinned
        .machine
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case(crate::routes::dispatch::CLOUD_MACHINE))
    {
        return Ok(Some(format!(
            "the ticket is pinned to machine {}",
            crate::routes::dispatch::CLOUD_MACHINE
        )));
    }
    if let Some(provider) = pinned.provider {
        return Ok(Some(format!("the ticket is pinned to provider {provider}")));
    }
    Ok(landing_freeze(conn, now)?.map(|_| "a landings-only freeze is in force".to_owned()))
}

/// The fastest machine that can take the landing now and is at least [`FASTER_BY`] times as
/// fast as the asker, if any, and each other machine that cannot take it, with the first
/// condition it fails.
fn target(
    conn: &Connection,
    ticket: &Ticket,
    ask: &LandingMove,
    now: Timestamp,
) -> ignite_store::Result<(Option<MoveTarget>, Vec<PassedOver>)> {
    let settings = fleet_settings::settings(conn)?;
    let speeds = machine_speeds::speeds(conn, &settings)?;
    let reports = capacity::latest(conn, now)?;
    let holds = provider_usage::held(conn, &settings, now)?;
    let tier = dispatch::label(&ticket.labels, "tier:");
    let machines = fleet::machines(conn)?;
    let here = machines
        .iter()
        .find(|machine| machine.id == ask.machine.as_str())
        .map_or(Speed::ONE, |machine| {
            machine_speeds::of(&speeds, &machine.name)
        });
    let mut peers = Vec::new();
    let mut passed_over = Vec::new();
    for machine in machines {
        if machine.id == ask.machine.as_str() {
            continue;
        }
        let speed = machine_speeds::of(&speeds, &machine.name);
        let state = settings.machine(&machine.name).state;
        let report = machine.id.parse().ok().and_then(|id| reports.get(&id));
        let reason = if state != MachineState::Active {
            Some(format!("is {state}"))
        } else if speed.value() < FASTER_BY * here.value() {
            Some(slower(speed, here))
        } else if let Some(report) = report {
            let pending = dispatch_mix::pending(conn, &machine.id, now)?;
            let offers = dispatch_mix::offers(report);
            let loads = dispatch_mix::peer_loads(&offers, &settings, &holds);
            if report.memory_pressed {
                Some("is under memory pressure".to_owned())
            } else if report.worker_room <= pending {
                Some(no_room(report.worker_room, pending))
            } else if report.build_space.is_none_or(|space| space.free == 0) {
                Some("has no free build slot".to_owned())
            } else {
                mix::choose(&loads, &offers, tier, None)
                    .err()
                    .map(|why| format!("offers no provider for the ticket ({why})"))
            }
        } else {
            Some("has not reported its capacity in the last minute".to_owned())
        };
        if let Some(reason) = reason {
            passed_over.push(PassedOver {
                machine: machine.name,
                reason,
            });
        } else {
            let (os, families) =
                fleet::parse_dispatch_capabilities(&machine.os, &machine.families)?;
            peers.push(Peer {
                name: machine.name,
                os,
                families,
                speed,
            });
        }
    }
    let required = Requirements::load(conn)?
        .for_ticket(ticket, None, &ask.files)
        .families;
    let (to, misfits) = choose(here, ticket.needs_os, &required, &peers);
    passed_over.extend(misfits);
    Ok((to, passed_over))
}

fn slower(speed: Speed, here: Speed) -> String {
    format!("runs checks at speed {speed}, not twice this machine's {here}")
}

fn no_room(room: u32, pending: u32) -> String {
    if pending == 0 {
        "has no room to start a worker".to_owned()
    } else {
        format!("its room for {room} workers is taken by {pending} reservations")
    }
}

/// The fastest of `peers` that fits the ticket and is at least [`FASTER_BY`] times as fast as
/// a machine at speed `here`, and each peer that does not, with why.
pub(super) fn choose(
    here: Speed,
    needs_os: Option<Os>,
    required: &[RequiredFamily],
    peers: &[Peer],
) -> (Option<MoveTarget>, Vec<PassedOver>) {
    let mut passed_over = Vec::new();
    let mut fits = Vec::new();
    for peer in peers {
        match misfit(here, needs_os, required, peer) {
            Some(reason) => passed_over.push(PassedOver {
                machine: peer.name.clone(),
                reason,
            }),
            None => fits.push(peer),
        }
    }
    let to = fits
        .into_iter()
        .max_by(|a, b| a.speed.cmp(&b.speed).then_with(|| b.name.cmp(&a.name)))
        .map(|peer| MoveTarget {
            machine: peer.name.clone(),
            speed: peer.speed,
            here,
        });
    (to, passed_over)
}

/// Why `peer` cannot take the landing, or `None` when it can.
fn misfit(
    here: Speed,
    needs_os: Option<Os>,
    required: &[RequiredFamily],
    peer: &Peer,
) -> Option<String> {
    if peer.speed.value() < FASTER_BY * here.value() {
        return Some(slower(peer.speed, here));
    }
    if let Some(os) = needs_os.filter(|os| *os != peer.os) {
        return Some(format!("runs {}, and the ticket needs {os}", peer.os));
    }
    required
        .iter()
        .find(|family| {
            !dispatch::families_fit(std::slice::from_ref(family), peer.os, &peer.families)
        })
        .map(|family| format!("does not run check family {} on {}", family.name, peer.os))
}

#[cfg(test)]
#[path = "dispatch_landing_move_tests.rs"]
mod tests;
