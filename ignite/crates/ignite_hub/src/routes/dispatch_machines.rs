//! Machine registration and heartbeat replies.

use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::json;

use ignite_core::fleet::MachineState;
use ignite_core::protocol::hub::{
    Heartbeat, HeartbeatReply, MachineFree, MachineRegister, MachineRegistered, NextReply, Pause,
};
use ignite_core::time::Timestamp;
use ignite_store::StoreError;
use ignite_store::hub::{action_runs, emergency, fleet, fleet_settings, machine_asks, tokens};

use super::{
    Answer, HUB_VERSION, Request, Response, done, failure, queue, sql_failure, store_failure, usage,
};
use cloud::Ask;

#[path = "dispatch_cloud.rs"]
pub mod cloud;

/// `POST /next`: reserves the next ticket for the asking machine, or for the cloud when the
/// cloud's launcher asks on its behalf (`cloud`), or says why there is none.
pub(super) fn next(conn: &mut Connection, free: &MachineFree, now: Timestamp) -> Answer {
    let mut phases = Phases::new();
    let answer = next_timed(conn, free, now, &mut phases);
    phases.finish();
    answer
}

fn next_timed(
    conn: &mut Connection,
    free: &MachineFree,
    now: Timestamp,
    phases: &mut Phases,
) -> Answer {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    phases.end("begin");
    fleet::lapse(&tx, now).map_err(|e| store_failure(&e))?;
    phases.end("lapse");
    let mut free = free.clone();
    if let Some((name, os, families)) =
        fleet::dispatch_capabilities(&tx, free.machine.as_str()).map_err(|e| store_failure(&e))?
    {
        if os != free.os {
            return Err(failure(
                400,
                "request OS differs from the machine's registration",
            ));
        }
        free.name = Some(name);
        free.families = families;
    }
    if free.name.is_none() {
        free.name = Some(free.machine.to_string());
    }
    phases.end("capabilities");
    if free.cloud {
        let asker = free.name.clone().unwrap_or_default();
        let ask = cloud::ask(&tx, &free, &asker, now).map_err(|e| store_failure(&e))?;
        phases.end("cloud");
        match ask {
            Err(refusal) => return Err(failure(403, &refusal)),
            Ok(Ask::Refused(reason)) => {
                tx.commit().map_err(sql_failure)?;
                let reply = NextReply::Nothing(free.explain.then_some(reason));
                return Ok(Response::json(200, &json!(reply)));
            }
            Ok(Ask::Manual(reservation)) => {
                tx.commit().map_err(sql_failure)?;
                let reply = NextReply::Reserved(*reservation);
                return Ok(Response::json(200, &json!(reply)));
            }
            Ok(Ask::Machine(machine)) => free = *machine,
        }
    } else {
        let routing = super::families::routing::Routing::load(&tx);
        free.offers = routing
            .map_err(|e| store_failure(&e))?
            .offers(free.name.as_deref().unwrap_or_default());
        phases.end("routing");
    }
    let mut answer = queue::next(&tx, &free, now).map_err(|e| store_failure(&e))?;
    phases.end("queue");
    if free.room.is_none()
        && let Ok(reservation) = &mut answer
    {
        reservation.provider = None;
    }
    let said = answer
        .as_ref()
        .map(|reservation| reservation.ticket.as_str())
        .map_err(|wait| wait.reason.as_str());
    machine_asks::record(&tx, &free, said, now).map_err(|e| store_failure(&e))?;
    let reply = match answer {
        Ok(reservation) => NextReply::Reserved(reservation),
        // Only a daemon that asked for the reason gets it; an older one reads `null`.
        Err(wait) => NextReply::Nothing(free.explain.then_some(wait.reason)),
    };
    tx.commit().map_err(sql_failure)?;
    phases.end("record");
    Ok(Response::json(200, &json!(reply)))
}

/// A `/next` phase that takes this long or longer is named on standard error.
const SLOW_PHASE: Duration = Duration::from_secs(1);

/// The phases of one `/next` request and how long each took. Each phase ends at its call to
/// [`Phases::end`], so the time since the previous call is that phase's. When any phase was
/// slow, every phase is printed once, so the slow one can be compared with the rest; the
/// server's slow-request log says only how long the whole request took.
struct Phases {
    last: Instant,
    took: Vec<(&'static str, Duration)>,
}

impl Phases {
    fn new() -> Self {
        Phases {
            last: Instant::now(),
            took: Vec::new(),
        }
    }

    fn end(&mut self, phase: &'static str) {
        self.took.push((phase, self.last.elapsed()));
        self.last = Instant::now();
    }

    fn finish(self) {
        if self.took.iter().any(|(_, took)| *took >= SLOW_PHASE) {
            let phases: Vec<String> = self
                .took
                .iter()
                .map(|(phase, took)| format!("{phase} {:.1} s", took.as_secs_f64()))
                .collect();
            eprintln!("ignite hub: slow /next phases: {}", phases.join(", "));
        }
    }
}

/// Refuses only the named reservation. A retry cannot affect a replacement or a claim.
pub(super) fn refuse_reservation(
    conn: &Connection,
    request: &Request,
    reservation: &ignite_core::protocol::hub::Reservation,
) -> Answer {
    super::same_machine(request, &reservation.machine)?;
    conn.execute(
        "DELETE FROM reservations
         WHERE ticket = ?1 AND machine = ?2 AND session = ?3 AND code = ?4",
        rusqlite::params![
            reservation.ticket.as_str(),
            reservation.machine.as_str(),
            reservation.session.as_str(),
            reservation.code,
        ],
    )
    .map_err(super::sql_failure)?;
    Ok(super::done())
}

/// Adds or updates the machine and answers with its write token. A new machine ID needs no token
/// and is issued one. A machine ID that already has a token registers again only with that token
/// as the bearer, so that nobody who can reach the hub can replace another machine's token, and
/// it keeps that token: `ignite install` registers the machine again while the daemon and its
/// verb processes still send the token they read when they started, and a new token would make
/// the hub refuse each of their writes with 401 until they restarted.
pub(super) fn register(
    conn: &mut Connection,
    request: &Request,
    machine: &MachineRegister,
    now: Timestamp,
) -> Answer {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    let mut kept = None;
    if tokens::has_token(&tx, &machine.machine).map_err(|e| store_failure(&e))? {
        let bearer = request
            .headers
            .iter()
            .find(|(name, _)| name == "authorization")
            .and_then(|(_, value)| value.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token.trim());
        // `writer` is set when the request carried a valid token and an `X-Actor`; a client
        // that sends only the bearer (`ignite install`) is checked here.
        let owner = match (&request.writer, bearer) {
            (Some(writer), _) => Some(writer.machine.clone()),
            (None, Some(token)) => tokens::verify(&tx, token).map_err(|e| store_failure(&e))?,
            (None, None) => None,
        };
        if owner.as_ref() != Some(&machine.machine) {
            return Err(failure(
                401,
                &format!(
                    "{} is already registered; send its current token as the bearer",
                    machine.machine
                ),
            ));
        }
        // Keeps the bearer only once it is known to be the machine's current token.
        if let Some(token) = bearer
            && tokens::verify(&tx, token)
                .map_err(|e| store_failure(&e))?
                .as_ref()
                == Some(&machine.machine)
        {
            kept = Some(token.to_owned());
        }
    }
    fleet::register(&tx, machine, now).map_err(|e| store_failure(&e))?;
    let token = match kept {
        Some(token) => token,
        None => tokens::issue(&tx, &machine.machine).map_err(|e| store_failure(&e))?,
    };
    tx.commit().map_err(sql_failure)?;
    Ok(Response::json(
        200,
        &json!(MachineRegistered {
            machine: machine.machine.clone(),
            token,
        }),
    ))
}

pub(super) fn heartbeat(conn: &mut Connection, beat: &Heartbeat, now: Timestamp) -> Answer {
    fleet::heartbeat(conn, beat, now).map_err(|error| match error {
        StoreError::Invalid(message) => failure(404, &message),
        other => store_failure(&other),
    })?;
    // A failure here must not cost the machine its heartbeat; the next one tries again.
    let reconciled = crate::upkeep::returning::reconcile(conn, beat, now).unwrap_or_else(|error| {
        eprintln!("ignite: claims of {} not reconciled: {error}", beat.machine);
        Vec::new()
    });
    // An order goes out with the build tickets it is carried out against.
    let shed = beat
        .sample
        .is_some()
        .then(|| sheds::take_order(conn, beat))
        .flatten();
    let stops = sheds::take_stops(conn, beat);
    // Like the stops, a failure here must not cost the machine its heartbeat. A run not
    // delivered is counted as failed after a while (see `action_runs`).
    // Actions name machines as `ignite.toml` does, by name rather than by ID.
    let actions = fleet::name_of(conn, beat.machine.as_str())
        .and_then(|name| match name {
            Some(name) => action_runs::take_orders(conn, &name, now),
            None => Ok(Vec::new()),
        })
        .unwrap_or_else(|error| {
            eprintln!(
                "ignite: action runs for {} not delivered: {error}",
                beat.machine
            );
            Vec::new()
        });
    // The heartbeat was recorded above. The reply only reads, so it can take a snapshot
    // without holding the write lock while assembling the fleet policy.
    let snapshot = conn
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(sql_failure)?;
    let hub_version: Option<String> = snapshot
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [HUB_VERSION],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_failure)?;
    let build_tickets = beat
        .sample
        .as_ref()
        .and_then(|sample| sheds::holdings(&snapshot, beat, sample, now));
    let pause = fleet::fleet_pause(&snapshot, now).map_err(|e| store_failure(&e))?;
    let reply = HeartbeatReply {
        fleet: Some(
            usage::notice(&snapshot, beat.machine.as_str(), now).map_err(|e| store_failure(&e))?,
        ),
        // A hub that never recorded its version asks no machine to update.
        hub_version: hub_version.unwrap_or_else(|| beat.version.clone()),
        emergency: emergency::in_force(&snapshot, now).map_err(|e| store_failure(&e))?,
        paused_everywhere: pause == fleet::FleetPause::Everything,
        paused_except_master: pause == fleet::FleetPause::ExceptHoldingMaster,
        reconciled,
        build_tickets,
        shed,
        stops,
        actions,
    };
    snapshot.commit().map_err(sql_failure)?;
    if let Some(sample) = &beat.sample
        && let Err(error) = super::queue::machine_snapshot::record(conn, beat, sample, now)
    {
        eprintln!(
            "ignite: machine snapshot for {} was not recorded: {error}",
            beat.machine
        );
    }
    Ok(Response::json(200, &json!(reply)))
}

/// Pauses or resumes hand-offs to one machine or to every machine. The pause of every machine
/// is the operator's own and leaves any emergency in force alone: in November 2026, resuming
/// hand-offs ended the automatic landings freeze too, and the incident commander had to declare
/// a new one and copy its allowances by hand.
pub(super) fn pause(
    conn: &mut Connection,
    pause: &Pause,
    request: &Request,
    now: Timestamp,
) -> Answer {
    if let Some(machine) = &pause.machine {
        let state = if pause.paused {
            MachineState::ChecksOnly
        } else {
            MachineState::Active
        };
        let actor = request
            .writer
            .as_ref()
            .map_or(machine.as_str(), |writer| writer.actor.as_str());
        fleet_settings::set_machine_state(conn, machine.as_str(), state, actor, now)
            .map_err(|e| store_failure(&e))?;
    } else {
        let fleet_pause = match (pause.paused, pause.except_holding_master) {
            (false, _) => fleet::FleetPause::None,
            (true, true) => fleet::FleetPause::ExceptHoldingMaster,
            (true, false) => fleet::FleetPause::Everything,
        };
        fleet::set_fleet_pause(conn, fleet_pause, now).map_err(|e| store_failure(&e))?;
    }
    Ok(done())
}

#[path = "dispatch_machines_shed.rs"]
pub(super) mod sheds;
