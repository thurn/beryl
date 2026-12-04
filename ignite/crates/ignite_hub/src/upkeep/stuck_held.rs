//! Tickets held in progress too long: stale claims are given back, and a long claim by an
//! active session is shown on the dashboard.
//!
//! A claim is stale when its session has stopped (its title starts with ⛔) or been idle for
//! more than 30 minutes, or when it has been in progress for more than six hours while its
//! session is not active. Upkeep asks the daemon holding the claim to stop the session, the way
//! `ignite pool stop` does: the daemon ends the worker, saves its tree's work on the remote and
//! releases the ticket with a comment. When there is no session and machine to ask, or the
//! daemon has not released the claim 30 minutes after the request, the hub releases the claim
//! itself, and the daemon's next heartbeat finds its ticket gone.
//!
//! These claims used to be reported in tickets for the justiciar, who released them by hand.
//! On 2026-12-03 that became a loop on the machine cygnus: a stopped session's claim was
//! reported, the report was closed, and the same claim was reported again, while the ticket did
//! not move. Releasing the claim ends the condition instead of describing it.
//!
//! A session is active when its worker is `working` and the hub saw it running a command or
//! received a command record within the last 30 minutes. A cloud session, which has no worker
//! row, is active when the hub received a command record or a transcript line from it within
//! the last 30 minutes. On a slow machine a card's landing
//! gate alone can run for hours, so an active session is never stopped. After a day it appears
//! as one card in the dashboard's attention section ([`active_held`]) until the claim ends,
//! which still shows a session that loops.

use std::collections::BTreeSet;

use rusqlite::{Connection, TransactionBehavior, params};

use ignite_core::protocol::hub::ClaimRecovery;
use ignite_core::protocol::hub::stop::StopOrder;
use ignite_core::protocol::tickets::{Status, Ticket, TicketQuery};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::shed::{self, UpkeepStop};
use ignite_store::hub::{fleet, session_titles, tickets};

use crate::routes::dispatch::CLOUD_MACHINE_PREFIX;
use crate::staging_landings::{StagingCheck, close_if_landed};
use crate::upkeep::offline::{self, Claim};
use crate::upkeep::parse_time;

/// How long a ticket may stay in progress while its session is not active, in seconds.
pub const HELD_SECONDS: f64 = 6.0 * 3_600.0;

/// How long a ticket may stay in progress with a stopped or idle session, in seconds. It is
/// also how long upkeep waits for a daemon to act on a stop before it releases the claim
/// itself.
pub const STOPPED_SECONDS: f64 = 30.0 * 60.0;

/// The mark a session puts at the start of its title when it stops unfinished.
const STOPPED_MARK: &str = "⛔";

/// How long a ticket may stay in progress while its session is active before the dashboard
/// shows it, in seconds.
pub const ACTIVE_HELD_SECONDS: f64 = 24.0 * 3_600.0;

/// Who the stop order and the release comment name.
const BY: &str = "the hub";

/// Why a ticket in progress has been held too long.
enum HeldFor {
    /// It has been in progress for more than [`ACTIVE_HELD_SECONDS`] and is still active.
    Active,
    /// It has been in progress for more than [`HELD_SECONDS`] without recent worker activity.
    Inactive,
    /// Its session's title starts with the stopped mark.
    Stopped,
    /// Its session has been idle for more than [`STOPPED_SECONDS`].
    Idle,
}

/// A ticket in progress too long: see [`HeldFor`].
struct Held {
    ticket: Ticket,
    claimed: Timestamp,
    minutes: u64,
    reason: HeldFor,
}

impl Held {
    fn stale(&self) -> bool {
        !matches!(self.reason, HeldFor::Active)
    }

    /// Why the claim is released, as a clause that follows "Released by the hub: ".
    fn why(&self) -> String {
        let Held {
            ticket,
            minutes,
            reason,
            ..
        } = self;
        let hours = minutes / 60;
        let session = ticket
            .session
            .as_ref()
            .map_or_else(|| "no session".to_owned(), |s| format!("session {s}"));
        match reason {
            HeldFor::Active => {
                format!("{session} has held the ticket for {hours} hours and is still active")
            }
            HeldFor::Inactive => format!(
                "{session} has held the ticket for {hours} hours and has run no command for \
                 over 30 minutes"
            ),
            HeldFor::Stopped => format!(
                "{session} has held the ticket for {minutes} min and its title starts with \
                 {STOPPED_MARK}, so it has stopped"
            ),
            HeldFor::Idle => format!(
                "{session} has held the ticket for {minutes} min and has been idle for over 30 \
                 minutes"
            ),
        }
    }
}

/// Every ticket in progress, read the way `GET /tickets?status=in_progress` reads them.
fn in_progress(conn: &Connection, now: Timestamp) -> Result<Vec<Ticket>> {
    let query = TicketQuery {
        status: Some(Status::InProgress),
        ..TicketQuery::default()
    };
    tickets::list(conn, &query, now)
}

fn find_held(conn: &Connection, tickets: Vec<Ticket>, now: Timestamp) -> Result<Vec<Held>> {
    let mut found = Vec::new();
    for ticket in tickets {
        let Some(claimed) = ticket
            .claimed_at
            .filter(|_| ticket.status == Status::InProgress)
        else {
            continue;
        };
        let held = now.seconds_since(claimed);
        if held <= STOPPED_SECONDS {
            continue;
        }
        let session = ticket.session.as_ref().map(|s| s.as_str().to_owned());
        let reason = if let Some(reason) = stopped_or_idle(conn, session.as_deref(), now)? {
            Some(reason)
        } else if held > HELD_SECONDS {
            let active = match &session {
                Some(session) => active(
                    conn,
                    session,
                    ticket
                        .machine
                        .as_ref()
                        .map(ignite_core::ids::MachineId::as_str),
                    ticket.id.as_str(),
                    claimed,
                    now,
                )?,
                None => false,
            };
            if active {
                (held > ACTIVE_HELD_SECONDS).then_some(HeldFor::Active)
            } else {
                Some(HeldFor::Inactive)
            }
        } else {
            None
        };
        let Some(reason) = reason else { continue };
        found.push(Held {
            ticket,
            claimed,
            minutes: (held / 60.0) as u64,
            reason,
        });
    }
    Ok(found)
}

/// The tickets whose claims are stale now, which [`release_held`] gives back. Tickets already
/// filed under the `held` signature close by themselves once their ticket leaves this set.
pub(super) fn stale_now(conn: &Connection, now: Timestamp) -> Result<BTreeSet<String>> {
    Ok(find_held(conn, in_progress(conn, now)?, now)?
        .into_iter()
        .filter(Held::stale)
        .map(|held| held.ticket.id.to_string())
        .collect())
}

/// Each ticket held by an active session for more than [`ACTIVE_HELD_SECONDS`], with the
/// whole hours it has been held, for the dashboard's attention section.
pub fn active_held(conn: &Connection, now: Timestamp) -> Result<Vec<(String, u64)>> {
    Ok(find_held(conn, in_progress(conn, now)?, now)?
        .into_iter()
        .filter(|held| !held.stale())
        .map(|held| (held.ticket.id.to_string(), held.minutes / 60))
        .collect())
}

/// Gives back every stale claim: asks its daemon to stop the session, or releases the claim at
/// the hub when there is no session and machine to ask or the daemon has not released it
/// [`STOPPED_SECONDS`] after the request. Returns the tickets released at the hub.
pub fn release_held(conn: &mut Connection, now: Timestamp) -> Result<Vec<String>> {
    release_held_checking(conn, now, None, &mut Vec::new())
}

/// Gives back every stale claim, closing any whose landing commit already reached `staging`
/// instead of stopping or releasing them.
pub(in crate::upkeep) fn release_held_checking(
    conn: &mut Connection,
    now: Timestamp,
    mut staging: Option<&mut StagingCheck<'_>>,
    landed: &mut Vec<String>,
) -> Result<Vec<String>> {
    let held = find_held(conn, in_progress(conn, now)?, now)?;
    let mut asked = BTreeSet::new();
    let mut released = Vec::new();
    let mut first_err = None;
    for held in held.iter().filter(|held| held.stale()) {
        let ticket = &held.ticket;
        let id = ticket.id.to_string();
        if let (Some(check), Some(session), Some(machine)) =
            (staging.as_deref_mut(), &ticket.session, &ticket.machine)
        {
            match close_if_landed(conn, check, &ticket.id, machine, session, now) {
                Ok(true) => {
                    landed.push(id);
                    continue;
                }
                Ok(false) => {}
                Err(error) => {
                    if first_err.is_none() {
                        first_err = Some(error);
                    }
                    asked.insert(id);
                    continue;
                }
            }
        }
        let earlier = shed::upkeep_stop(conn, &id)?.filter(|stop| stop.claimed_at == held.claimed);
        let text = match (&ticket.session, &ticket.machine, earlier) {
            (Some(session), Some(machine), None) => {
                let order = StopOrder {
                    ticket: ticket.id.clone(),
                    session: session.clone(),
                    reason: held.why(),
                    by: BY.to_owned(),
                    discard: false,
                    claim: ticket.tree.clone().map(|tree| ClaimRecovery {
                        tree,
                        version: ticket.version,
                    }),
                };
                let stop = UpkeepStop {
                    claimed_at: held.claimed,
                    at: now,
                };
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                shed::order_stop(&tx, machine.as_str(), &order)?;
                shed::record_upkeep_stop(&tx, &id, &stop)?;
                tx.commit()?;
                asked.insert(id);
                continue;
            }
            (Some(_), Some(_), Some(stop)) if now.seconds_since(stop.at) < STOPPED_SECONDS => {
                asked.insert(id);
                continue;
            }
            (Some(_), Some(machine), Some(stop)) => format!(
                "Released by the hub: {}. The hub asked machine {machine} to stop the session \
                 at {}, and the claim was still held {} min later. Any work the session saved \
                 is on the remote. The ticket is back in the queue.",
                held.why(),
                stop.at,
                (now.seconds_since(stop.at) / 60.0) as u64,
            ),
            _ => format!(
                "Released by the hub: {}. No session and machine are recorded for the claim, so \
                 there was no worker to stop. Any work saved for the ticket is on the remote. The \
                 ticket is back in the queue.",
                held.why()
            ),
        };
        if release_at_hub(conn, held, text, now)? {
            released.push(id);
        }
    }
    shed::forget_upkeep_stops(conn, &asked)?;
    if let Some(error) = first_err {
        return Err(error);
    }
    Ok(released)
}

/// Releases `held`'s claim at the hub if the ticket still has the same claim.
fn release_at_hub(
    conn: &mut Connection,
    held: &Held,
    text: String,
    now: Timestamp,
) -> Result<bool> {
    let ticket = &held.ticket;
    let id = ticket.id.as_str();
    let mut tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let still_claimed = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM tickets
         WHERE id = ?1 AND status = 'in_progress' AND claimed_at = ?2)",
        params![id, held.claimed.to_string()],
        |row| row.get::<_, bool>(0),
    )?;
    if !still_claimed {
        return Ok(false);
    }
    let claim = Claim {
        id,
        assignee: ticket.assignee.as_deref(),
        machine: ticket
            .machine
            .as_ref()
            .map(ignite_core::ids::MachineId::as_str),
        // The session stopped or went idle, so it is not to get the ticket back by itself.
        record: None,
        text,
    };
    let released = offline::give_back(&mut tx, claim, now)?;
    tx.commit()?;
    Ok(released)
}

/// Whether the worker holding `ticket` is working and had command activity within
/// [`STOPPED_SECONDS`]. A daemon can finish a detached verb before its worker collects the
/// result, and `ignite run` has no command record, so keep counting the last live heartbeat.
fn active(
    conn: &Connection,
    session: &str,
    machine: Option<&str>,
    ticket: &str,
    claimed: Timestamp,
    now: Timestamp,
) -> Result<bool> {
    let cutoff = now.plus_seconds(-STOPPED_SECONDS).max(claimed);
    if machine.is_some_and(|machine| machine.starts_with(CLOUD_MACHINE_PREFIX)) {
        // A cloud session has no worker row, because no daemon sends heartbeats for it. It is
        // active while it sends command records or transcript lines. On 2026-12-04 a cloud
        // landing still running its gate after six hours was stopped as inactive, and its work
        // was lost, though the hub had a record from it minutes before.
        return Ok(conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM records WHERE session = ?1 AND at >= ?2)
                 OR EXISTS (SELECT 1 FROM transcript_lines
                            WHERE session = ?1 AND COALESCE(at, stored_at) >= ?2)",
            params![session, cutoff.to_string()],
            |row| row.get(0),
        )?);
    }
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM workers
         WHERE session = ?1 AND ticket = ?2 AND state = 'working'
           AND (last_running_at >= ?3
                OR EXISTS (SELECT 1 FROM records WHERE session = ?1 AND at >= ?3)))",
        params![session, ticket, cutoff.to_string()],
        |row| row.get(0),
    )?)
}

/// Whether the session holding a ticket has had a title starting with the stopped mark, or been
/// idle, for more than [`STOPPED_SECONDS`].
fn stopped_or_idle(
    conn: &Connection,
    session: Option<&str>,
    now: Timestamp,
) -> Result<Option<HeldFor>> {
    let Some(session) = session else {
        return Ok(None);
    };
    let longer = |since: &str| -> Result<bool> {
        Ok(now.seconds_since(parse_time(since)?) > STOPPED_SECONDS)
    };
    if let Some((title, updated)) = session_titles::get(conn, session)?
        && title.starts_with(STOPPED_MARK)
        && longer(&updated)?
    {
        return Ok(Some(HeldFor::Stopped));
    }
    if let Some(since) = fleet::idle_since(conn, session)?
        && longer(&since)?
    {
        return Ok(Some(HeldFor::Idle));
    }
    Ok(None)
}
