//! Machine registration and heartbeat replies.

use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::json;

use ignite_core::fleet::MachineState;
use ignite_core::ids::TicketId;
use ignite_core::protocol::hub::{
    Heartbeat, HeartbeatReply, MachineFree, MachineRegister, MachineRegistered, NextReply, Pause,
    Reservation,
};
use ignite_core::time::Timestamp;
use ignite_store::StoreError;
use ignite_store::hub::{action_runs, emergency, fleet, fleet_settings, machine_asks, tokens};

use super::{
    Answer, HUB_VERSION, Request, Response, done, failure, queue, sql_failure, store_failure, usage,
};
use cloud::Ask;
use queue::choice::Committed;

#[path = "dispatch_cloud.rs"]
pub mod cloud;

/// `POST /next`: reserves the next ticket for the asking machine, or for the cloud when the
/// cloud's launcher asks on its behalf (`cloud`), or says why there is none.
///
/// The choice is made in a read snapshot ([`choose`]), which takes no write lock, and only its
/// writes run in an `IMMEDIATE` transaction ([`write`]). When the write finds the chosen ticket
/// taken by another machine in between, the choice is made once more; a second such loss
/// answers that there is nothing, so a burst of asks cannot loop.
pub(super) fn next(conn: &mut Connection, free: &MachineFree, now: Timestamp) -> Answer {
    let mut phases = Phases::new();
    let answer = next_with(conn, free, now, &mut phases, &mut |_| {});
    phases.finish();
    answer
}

/// Why `/next` gives nothing when the ticket it chose was taken twice while it chose.
const TAKEN: &str = "the ticket was taken while choosing";

/// The most times one `/next` chooses: twice for a ticket taken in between, and once more after
/// releasing reservations that may no longer start.
const MAX_CHOICES: usize = 4;

/// [`next`], calling `between` after each choice and before its write, where a test makes
/// another connection's change.
fn next_with(
    conn: &mut Connection,
    free: &MachineFree,
    now: Timestamp,
    phases: &mut Phases,
    between: &mut dyn FnMut(&Plan),
) -> Answer {
    lapse_due(conn, now)?;
    phases.end("lapse");
    let mut taken = 0;
    for _ in 0..MAX_CHOICES {
        let plan = read_only(conn, |snapshot| choose(snapshot, free, now))?;
        phases.end("choose");
        between(&plan);
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_failure)?;
        phases.end("lock");
        fleet::lapse(&tx, now).map_err(|e| store_failure(&e))?;
        let written = write(&tx, plan, taken + 1 == 2, now)?;
        tx.commit().map_err(sql_failure)?;
        phases.end("write");
        match written {
            Written::Reply(reply) => return Ok(Response::json(200, &json!(reply))),
            Written::Taken => taken += 1,
            Written::Released => {}
        }
    }
    let reply = NextReply::Nothing(free.explain.then(|| TAKEN.to_owned()));
    Ok(Response::json(200, &json!(reply)))
}

/// Lapses expired reservations before choosing, so their tickets can be chosen. It takes the
/// write lock only when a point query finds one.
fn lapse_due(conn: &mut Connection, now: Timestamp) -> Result<(), Response> {
    let due: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM reservations WHERE expires_at <= ?1)",
            [now.to_string()],
            |row| row.get(0),
        )
        .map_err(sql_failure)?;
    if due {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_failure)?;
        fleet::lapse(&tx, now).map_err(|e| store_failure(&e))?;
        tx.commit().map_err(sql_failure)?;
    }
    Ok(())
}

/// Runs `read` in a `DEFERRED` transaction, which in WAL mode is a snapshot that takes no write
/// lock, with `query_only` on, so that a write slipped into the choice fails in tests instead of
/// taking the write lock in the middle of it.
fn read_only<T>(
    conn: &mut Connection,
    read: impl FnOnce(&Connection) -> Result<T, Response>,
) -> Result<T, Response> {
    let snapshot = conn
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(sql_failure)?;
    snapshot
        .pragma_update(None, "query_only", true)
        .map_err(sql_failure)?;
    let result = read(&snapshot);
    // The connection is used again by later requests, so `query_only` is turned off whatever
    // the read returned.
    let reset = snapshot.pragma_update(None, "query_only", false);
    drop(snapshot);
    reset.map_err(sql_failure)?;
    result
}

/// What [`choose`] decided, for [`write`].
enum Plan {
    /// The cloud starts nothing. `machine` is the cloud pseudo-machine's ask, recorded so the
    /// Fleet page shows the reason; `explain` is whether the launcher asked for it.
    CloudRefused {
        machine: Box<MachineFree>,
        reason: String,
        explain: bool,
    },
    /// A manual cloud reservation the launcher has not launched.
    CloudManual(Box<Reservation>),
    /// Automatic Codex Cloud dispatch picked `ticket` to reserve for `cloud` on Codex.
    CloudCodex {
        ticket: TicketId,
        machine: Box<MachineFree>,
    },
    /// The queue's choice for `free`, the asking machine (or the cloud) as dispatch sees it.
    Queue {
        free: Box<MachineFree>,
        choice: queue::choice::Choice,
    },
}

/// The read half of `/next`: everything it decides, without writing.
fn choose(conn: &Connection, free: &MachineFree, now: Timestamp) -> Result<Plan, Response> {
    let mut free = free.clone();
    if let Some((name, os, families)) =
        fleet::dispatch_capabilities(conn, free.machine.as_str()).map_err(|e| store_failure(&e))?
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
    if free.cloud {
        let asker = free.name.clone().unwrap_or_default();
        match cloud::ask(conn, &free, &asker, now).map_err(|e| store_failure(&e))? {
            Err(refusal) => return Err(failure(403, &refusal)),
            Ok(Ask::Refused { reason, machine }) => {
                return Ok(Plan::CloudRefused {
                    machine,
                    reason,
                    explain: free.explain,
                });
            }
            Ok(Ask::Manual(reservation)) => return Ok(Plan::CloudManual(reservation)),
            Ok(Ask::Codex { ticket, machine }) => {
                return Ok(Plan::CloudCodex { ticket, machine });
            }
            Ok(Ask::Machine(machine)) => free = *machine,
        }
    } else {
        let routing = super::families::routing::Routing::load(conn);
        free.offers = routing
            .map_err(|e| store_failure(&e))?
            .offers(free.name.as_deref().unwrap_or_default());
    }
    let choice = queue::next(conn, &free, now).map_err(|e| store_failure(&e))?;
    Ok(Plan::Queue {
        free: Box::new(free),
        choice,
    })
}

/// What [`write`] did.
enum Written {
    Reply(NextReply),
    /// The chosen ticket was taken in between; choose again.
    Taken,
    /// Reservations that may no longer start were released; choose again.
    Released,
}

/// The write half of `/next`, inside the caller's `IMMEDIATE` transaction. `last` says this is
/// the last choice the request makes, so a ticket taken in between is answered as nothing.
fn write(conn: &Connection, plan: Plan, last: bool, now: Timestamp) -> Result<Written, Response> {
    let (free, choice) = match plan {
        Plan::CloudRefused {
            machine,
            reason,
            explain,
        } => {
            machine_asks::record(conn, &machine, Err(&reason), now)
                .map_err(|e| store_failure(&e))?;
            return Ok(Written::Reply(NextReply::Nothing(
                explain.then_some(reason),
            )));
        }
        Plan::CloudManual(reservation) => {
            let waiting =
                queue::choice::waiting_manual(conn, &reservation.ticket, &reservation.code)
                    .map_err(|e| store_failure(&e))?;
            return Ok(if waiting {
                Written::Reply(NextReply::Reserved(*reservation))
            } else {
                Written::Taken
            });
        }
        Plan::CloudCodex { ticket, machine } => {
            let reserved =
                cloud::reserve_codex(conn, &ticket, now).map_err(|e| store_failure(&e))?;
            return Ok(match reserved {
                Some(reservation) => {
                    machine_asks::record(conn, &machine, Ok(reservation.ticket.as_str()), now)
                        .map_err(|e| store_failure(&e))?;
                    Written::Reply(NextReply::Reserved(reservation))
                }
                None if !last => Written::Taken,
                None => {
                    machine_asks::record(conn, &machine, Err(TAKEN), now)
                        .map_err(|e| store_failure(&e))?;
                    Written::Reply(NextReply::Nothing(
                        machine.explain.then(|| TAKEN.to_owned()),
                    ))
                }
            });
        }
        Plan::Queue { free, choice } => (free, choice),
    };
    let committed = queue::choice::commit(conn, choice, now).map_err(|e| store_failure(&e))?;
    let mut answer = match committed {
        Committed::Answer(answer) => answer,
        Committed::Released => return Ok(Written::Released),
        Committed::Taken if !last => return Ok(Written::Taken),
        Committed::Taken => Err(TAKEN.to_owned().into()),
    };
    if free.room.is_none()
        && let Ok(reservation) = &mut answer
    {
        reservation.provider = None;
    }
    let said = answer
        .as_ref()
        .map(|reservation| reservation.ticket.as_str())
        .map_err(|wait| wait.reason.as_str());
    machine_asks::record(conn, &free, said, now).map_err(|e| store_failure(&e))?;
    Ok(Written::Reply(match answer {
        Ok(reservation) => NextReply::Reserved(reservation),
        // Only a daemon that asked for the reason gets it; an older one reads `null`.
        Err(wait) => NextReply::Nothing(free.explain.then_some(wait.reason)),
    }))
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

/// Ends the machine's planned shutdown once it has rebooted, so that its first heartbeat back
/// restores its state and the reply's notice already carries it.
fn end_shutdown(
    conn: &mut Connection,
    beat: &Heartbeat,
    now: Timestamp,
) -> ignite_store::Result<()> {
    if let Some(name) = fleet::name_of(conn, beat.machine.as_str())? {
        crate::upkeep::machine_states::returned(conn, &name, beat.booted_at, now)?;
    }
    Ok(())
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
    // Like the reconciliation, a failure here leaves the shutdown to the next heartbeat.
    if let Err(error) = end_shutdown(conn, beat, now) {
        eprintln!(
            "ignite: the shutdown of {} was not ended: {error}",
            beat.machine
        );
    }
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

#[cfg(test)]
#[path = "dispatch_next_tests.rs"]
mod next_tests;
