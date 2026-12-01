//! `POST /landing/move`: whether a pool worker's landing should move to a much faster machine
//! (see `ignite_core::protocol::hub::landing_move`).
//!
//! The landing moves when a machine at least twice as fast as the asker can take it now: it is
//! active and reported in the last minute without memory pressure, has worker room and a free
//! build slot, runs the operating system the ticket needs and every check family the branch's
//! files require, and offers a provider for the ticket's tier. A ticket pinned to a machine or a
//! provider, a `lane:` ticket that continues in one session, and any landing while a
//! landings-only freeze is in force stay where they are. When the landing moves, the ticket's
//! metadata records it under [`LANDING_MOVED`], so the worker's release that follows is not
//! counted and leaves a landing retry (see `dispatch_releases.rs`).

use std::collections::BTreeMap;

use rusqlite::{Connection, TransactionBehavior};
use serde_json::{Value, json};

use ignite_core::config::Os;
use ignite_core::dispatch::{self, RequiredFamily};
use ignite_core::fleet::MachineState;
use ignite_core::machine_speed::Speed;
use ignite_core::mix;
use ignite_core::protocol::hub::landing_move::{LandingMove, LandingMoveReply, MoveTarget};
use ignite_core::protocol::tickets::{Operation, Status, Ticket};
use ignite_core::time::Timestamp;
use ignite_store::hub::{capacity, fleet, fleet_settings, machine_speeds, pins, provider_usage};

use super::families::Requirements;
use super::mix as dispatch_mix;
use super::releasing::landing_freeze;
use super::{Answer, Response, apply_in, load, sql_failure, store_failure};

/// The ticket metadata key that names the machine a landing moved away from.
pub(super) const LANDING_MOVED: &str = "landing_moved_from";

/// A machine at least this many times as fast as the asker takes its landing.
const FASTER_BY: f64 = 2.0;

/// A machine that could take the landing now.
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
    let to = if movable(&tx, &ticket, ask, now).map_err(|e| store_failure(&e))? {
        target(&tx, &ticket, ask, now).map_err(|e| store_failure(&e))?
    } else {
        None
    };
    if let Some(to) = &to {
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
    Ok(Response::json(200, &json!(LandingMoveReply { to })))
}

/// Whether the ticket's landing may leave the asking machine at all.
fn movable(
    conn: &Connection,
    ticket: &Ticket,
    ask: &LandingMove,
    now: Timestamp,
) -> ignite_store::Result<bool> {
    let held_here = ticket.status == Status::InProgress
        && ticket.session.as_ref() == Some(&ask.session)
        && ticket.machine.as_ref() == Some(&ask.machine);
    if !held_here || !ask.session.is_cli() || dispatch::label(&ticket.labels, "lane:").is_some() {
        return Ok(false);
    }
    let pinned = pins::of(conn, ticket.id.as_str())?;
    Ok(pinned.machine.is_none()
        && pinned.provider.is_none()
        && landing_freeze(conn, now)?.is_none())
}

/// The fastest machine that can take the landing now and is at least [`FASTER_BY`] times as
/// fast as the asker, if any.
fn target(
    conn: &Connection,
    ticket: &Ticket,
    ask: &LandingMove,
    now: Timestamp,
) -> ignite_store::Result<Option<MoveTarget>> {
    let settings = fleet_settings::settings(conn)?;
    let speeds = machine_speeds::speeds(conn, &settings)?;
    let reports = capacity::latest(conn, now)?;
    let holds = provider_usage::held(conn, &settings, now)?;
    let tier = dispatch::label(&ticket.labels, "tier:");
    let mut here = Speed::ONE;
    let mut peers = Vec::new();
    for machine in fleet::machines(conn)? {
        let speed = machine_speeds::of(&speeds, &machine.name);
        if machine.id == ask.machine.as_str() {
            here = speed;
            continue;
        }
        if settings.machine(&machine.name).state != MachineState::Active {
            continue;
        }
        let Some(report) = machine.id.parse().ok().and_then(|id| reports.get(&id)) else {
            continue;
        };
        let room =
            report
                .worker_room
                .saturating_sub(dispatch_mix::pending(conn, &machine.id, now)?);
        let slot = report.build_space.is_some_and(|space| space.free > 0);
        let offers = dispatch_mix::offers(report);
        let loads = dispatch_mix::peer_loads(&offers, &settings, &holds);
        let provider = mix::choose(&loads, &offers, tier, None).is_ok();
        if report.memory_pressed || room == 0 || !slot || !provider {
            continue;
        }
        let (os, families) = fleet::parse_dispatch_capabilities(&machine.os, &machine.families)?;
        peers.push(Peer {
            name: machine.name,
            os,
            families,
            speed,
        });
    }
    let required = Requirements::load(conn)?.for_ticket(ticket.id.as_str(), None, &ask.files);
    Ok(choose(here, ticket.needs_os, &required, &peers))
}

/// The fastest of `peers` that fits the ticket and is at least [`FASTER_BY`] times as fast as
/// a machine at speed `here`.
pub(super) fn choose(
    here: Speed,
    needs_os: Option<Os>,
    required: &[RequiredFamily],
    peers: &[Peer],
) -> Option<MoveTarget> {
    peers
        .iter()
        .filter(|peer| {
            peer.speed.value() >= FASTER_BY * here.value()
                && needs_os.is_none_or(|os| os == peer.os)
                && dispatch::families_fit(required, peer.os, &peer.families)
        })
        .max_by(|a, b| a.speed.cmp(&b.speed).then_with(|| b.name.cmp(&a.name)))
        .map(|peer| MoveTarget {
            machine: peer.name.clone(),
            speed: peer.speed,
            here,
        })
}

#[cfg(test)]
#[path = "dispatch_landing_move_tests.rs"]
mod tests;
