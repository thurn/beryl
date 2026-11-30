//! Tickets held in progress too long, reported for the justiciar to look at.
//!
//! A ticket is reported when it has been in progress for more than six hours while its session
//! is not active, for more than a day even while it is, or for more than 30 minutes by a session
//! that has stopped (its title starts with ⛔) or been idle that long.
//!
//! A session is active when its worker is `working` and the hub saw it running a command or
//! received a command record within the last 30 minutes. On a slow machine a card's landing
//! gate alone can run for hours, and a justiciar that read a six-hour report on such a ticket
//! released it while its landing gate was passing. The next worker then started again hours
//! later, from nothing. An active session gets one report per claim after a day, which still
//! catches one that loops.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use ignite_core::ids::SessionId;
use ignite_core::protocol::tickets::{Graph, Status, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::{fleet, session_titles, tickets};

use crate::upkeep::filing::{self, Filed, Filing, UPKEEP};
use crate::upkeep::parse_time;
use crate::upkeep::signature::Signature;

/// How long a ticket may stay in progress before a ticket reports it, in seconds.
pub const HELD_SECONDS: f64 = 6.0 * 3_600.0;

/// How long a ticket may stay in progress with a stopped or idle session, in seconds.
pub const STOPPED_SECONDS: f64 = 30.0 * 60.0;

/// How long upkeep waits before reporting the same stalled claim again after a session closes
/// its report, in seconds.
pub const HELD_REFILE_COOLDOWN_SECONDS: f64 = 2.0 * 3_600.0;

/// The mark a session puts at the start of its title when it stops unfinished.
const STOPPED_MARK: &str = "⛔";

/// How long a ticket may stay in progress while its session is active, in seconds.
pub const ACTIVE_HELD_SECONDS: f64 = 24.0 * 3_600.0;

/// The label on a ticket for the justiciar to look at.
const JUSTICIAR: &str = ignite_core::dispatch::JUSTICIAR;

/// Why a ticket in progress is reported.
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
pub(super) struct Held {
    pub(super) ticket: String,
    claimed: Timestamp,
    title: String,
    minutes: u64,
    session: String,
    machine: String,
    reason: HeldFor,
    /// Minutes since the session last recorded a command, if it has recorded one.
    last_command: Option<u64>,
}

pub(super) fn find_held(conn: &Connection, graph: &Graph, now: Timestamp) -> Result<Vec<Held>> {
    let mut found = Vec::new();
    for entry in &graph.tickets {
        let ticket = &entry.ticket;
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
        let session = ticket.session.as_ref().map(SessionId::as_str);
        let last_command = match session {
            Some(session) => minutes_since_command(conn, session, claimed, now)?,
            None => None,
        };
        let reason = if let Some(reason) = stopped_or_idle(conn, session, now)? {
            Some(reason)
        } else if held > HELD_SECONDS {
            let active = match session {
                Some(session) => active(
                    conn,
                    session,
                    ticket.id.as_str(),
                    claimed,
                    now,
                    last_command,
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
            ticket: ticket.id.to_string(),
            claimed,
            title: ticket.title.clone(),
            minutes: (held / 60.0) as u64,
            session: session
                .map(str::to_owned)
                .or_else(|| ticket.assignee.clone())
                .unwrap_or_else(|| "unknown".to_owned()),
            machine: ticket
                .machine
                .as_ref()
                .map_or_else(|| "unknown".to_owned(), ToString::to_string),
            reason,
            last_command,
        });
    }
    Ok(found)
}

/// Whether the worker holding `ticket` is working and had command activity within
/// [`STOPPED_SECONDS`]. A daemon can finish a detached verb before its worker collects the
/// result, and `ignite run` has no command record, so keep counting the last live heartbeat.
fn active(
    conn: &Connection,
    session: &str,
    ticket: &str,
    claimed: Timestamp,
    now: Timestamp,
    last_command: Option<u64>,
) -> Result<bool> {
    let cutoff = now.plus_seconds(-STOPPED_SECONDS).max(claimed);
    let recorded_recently =
        last_command.is_some_and(|minutes| minutes as f64 * 60.0 <= STOPPED_SECONDS);
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM workers
         WHERE session = ?1 AND ticket = ?2 AND state = 'working'
           AND (last_running_at >= ?3 OR ?4))",
        params![session, ticket, cutoff.to_string(), recorded_recently],
        |row| row.get(0),
    )?)
}

/// Minutes since `session` last recorded a command, counting only commands since `claimed`.
/// The records cover every `ignite` command a session runs, including `ignite check`, whose
/// records name no ticket.
fn minutes_since_command(
    conn: &Connection,
    session: &str,
    claimed: Timestamp,
    now: Timestamp,
) -> Result<Option<u64>> {
    let at: Option<String> = conn.query_row(
        "SELECT max(at) FROM records WHERE at >= ?2 AND session = ?1",
        [session, &claimed.to_string()],
        |row| row.get(0),
    )?;
    let Some(at) = at else { return Ok(None) };
    Ok(Some(
        (now.seconds_since(parse_time(&at)?).max(0.0) / 60.0) as u64,
    ))
}

/// The age alert stays acknowledged for this claim. A stalled worker can be reported again
/// after the cooldown, scoped to the claim and the condition previously reported.
pub(super) fn file_held(
    conn: &mut Connection,
    held: &Held,
    now: Timestamp,
) -> Result<Option<Filed>> {
    let filing = held_filing(held);
    let key = filing.signature.key();
    let claimed = held.claimed.to_string();
    let active_after = held.claimed.plus_seconds(ACTIVE_HELD_SECONDS).to_string();
    filing::file_if(conn, UPKEEP, &filing, now, |tx| {
        let still_claimed = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tickets
             WHERE id = ?1 AND status = 'in_progress' AND claimed_at = ?2)",
            params![held.ticket, claimed],
            |row| row.get::<_, bool>(0),
        )?;
        if !still_claimed {
            return Ok(false);
        }
        if matches!(held.reason, HeldFor::Active) {
            // Older reports always used the age limit after a day, even without checking
            // whether the session was still active.
            let reported = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM tickets
                 WHERE json_extract(metadata, '$.ignite_signature') = ?1
                   AND (EXISTS (SELECT 1 FROM json_each(metadata, '$.ignite_sightings')
                                WHERE value = ?2)
                        OR (created_at > ?3
                            AND json_extract(metadata, '$.ignite_sightings[0]') = 'held')))",
                params![key, filing.evidence, active_after],
                |row| row.get::<_, bool>(0),
            )?;
            Ok(!reported)
        } else {
            Ok(!held_recently_closed(
                tx,
                &key,
                &filing.evidence,
                &claimed,
                &active_after,
                now,
            )?)
        }
    })
}

/// Reports written before evidence named the claim and condition used the single sighting
/// `held`. Keep their cooldown for stalled work if they were filed before the claim's day-long
/// limit, when an alert could only come from a stalled session.
fn held_recently_closed(
    conn: &Connection,
    key: &str,
    evidence: &str,
    claimed: &str,
    active_after: &str,
    now: Timestamp,
) -> Result<bool> {
    let newest: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT id, closed_at, metadata FROM tickets
             WHERE json_extract(metadata, '$.ignite_signature') = ?1
               AND status = 'closed' AND closed_at IS NOT NULL
               AND (EXISTS (SELECT 1 FROM json_each(metadata, '$.ignite_sightings')
                            WHERE value = ?2)
                    OR (created_at BETWEEN ?3 AND ?4
                        AND json_extract(metadata, '$.ignite_sightings[0]') = 'held'
                        AND json_array_length(metadata, '$.ignite_sightings') = 1))
             ORDER BY closed_at DESC, id DESC LIMIT 1",
            [key, evidence, claimed, active_after],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((id, closed_at, metadata)) = newest else {
        return Ok(false);
    };
    if now.seconds_since(parse_time(&closed_at)?) >= HELD_REFILE_COOLDOWN_SECONDS {
        return Ok(false);
    }
    let auto_closed = metadata
        .as_deref()
        .and_then(|json| serde_json::from_str::<Value>(json).ok())
        .is_some_and(|meta| meta.get(filing::AUTO_CLOSED_KEY).is_some());
    if auto_closed {
        return Ok(false);
    }
    let closed_by_upkeep = tickets::history(conn, &id)?
        .into_iter()
        .rev()
        .find(|row| row.change.pointer("/status/1").and_then(Value::as_str) == Some("closed"))
        .is_some_and(|row| row.actor == UPKEEP.actor);
    Ok(!closed_by_upkeep)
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

fn held_filing(held: &Held) -> Filing {
    let Held {
        ticket,
        claimed,
        title,
        minutes,
        session,
        machine,
        reason,
        last_command,
    } = held;
    let hours = minutes / 60;
    let (condition, heading, how) = match reason {
        HeldFor::Active => (
            "active",
            format!("Ticket {ticket} is still active after {hours} hours"),
            format!("held for {hours} hours by an active session: {session} on machine {machine}"),
        ),
        HeldFor::Inactive => (
            "inactive",
            format!("Ticket {ticket} has been in progress for {hours} hours"),
            format!("held for {hours} hours by session {session} on machine {machine}"),
        ),
        HeldFor::Stopped => (
            "stopped",
            format!("Ticket {ticket} is held by a stopped session"),
            format!(
                "held {minutes} min by a session titled {STOPPED_MARK}: {session} on machine \
                 {machine}"
            ),
        ),
        HeldFor::Idle => (
            "idle",
            format!("Ticket {ticket} is held by an idle session"),
            format!("held {minutes} min by an idle session: {session} on machine {machine}"),
        ),
    };
    let last = match last_command {
        Some(minutes) => format!(" Its session last recorded a command {minutes} min ago."),
        None => " Its session has recorded no command.".to_owned(),
    };
    let action = if matches!(reason, HeldFor::Active) {
        "Check whether the session is still making progress."
    } else {
        "A session that stopped, a worker that lost the ticket or a ticket too large for one \
         session leaves it so. Find out which, and release, split or finish the ticket."
    };
    Filing {
        signature: Signature::of_subject(ticket, "held"),
        evidence: format!("{condition}:{claimed}"),
        fields: TicketFields {
            title: Some(heading),
            body: Some(format!("{ticket} ({title}) is {how}.{last} {action}")),
            ticket_type: Some(TicketType::Task),
            priority: Some(1),
            labels: Some(vec![JUSTICIAR.to_owned()]),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: false,
    }
}
