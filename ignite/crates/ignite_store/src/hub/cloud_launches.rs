//! Manual cloud launches: reservations of the pseudo-machine `cloud` that the operator made with
//! `ignite fleet cloud launch <ticket>`, so that a chosen ticket runs in a cloud session while
//! the fleet's cloud policy is off. Dispatch gives the launcher a manual reservation before it
//! reads the policy, and `POST /cloud/launches` marks it launched when it mints the ticket's
//! code, so that the launcher is given it only once.
//!
//! A manual launch names the provider its session runs with ([`CloudProvider`]), which is kept
//! in the reservation's `provider` column. A row whose column is empty, as every row made before
//! the provider was kept, is Claude's. Dispatch gives a launcher only the manual reservations of
//! providers it offers.
//!
//! Each manual launch, and each one that lapses unclaimed, is an entry in the fleet's change
//! log, which `ignite fleet` and the Fleet page show.

use rusqlite::{Connection, OptionalExtension, params};

use ignite_core::ids::{MachineId, SessionId, TicketId};
use ignite_core::protocol::cloud::{CloudProvider, WaitingCloudLaunch};
use ignite_core::protocol::hub::Reservation;
use ignite_core::time::Timestamp;

use super::{fleet, fleet_settings};
use crate::{Result, StoreError};

/// How long a manual reservation lives: long enough for a launcher round (15 seconds) and a
/// launch turn, which starts the session that claims the ticket.
pub const MANUAL_RESERVATION_SECONDS: f64 = 1800.0;

/// Reserves `ticket` for the machine `machine` (the cloud) as a manual launch by `actor` for
/// `provider`, and records the launch in the change log. The caller runs [`fleet::lapse`] first
/// and has checked that the ticket is unreserved.
pub fn reserve(
    conn: &Connection,
    ticket: &TicketId,
    machine: &MachineId,
    provider: CloudProvider,
    actor: &str,
    now: Timestamp,
) -> Result<Reservation> {
    let invalid = |error: ignite_core::ids::IdError| StoreError::Invalid(error.to_string());
    let reservation = Reservation {
        ticket: ticket.clone(),
        machine: machine.clone(),
        session: SessionId::new(format!("reservation-{}", fleet::reservation_code()?))
            .map_err(invalid)?,
        expires_at: now.plus_seconds(MANUAL_RESERVATION_SECONDS),
        code: fleet::reservation_code()?,
        provider: Some(provider.as_str().to_owned()),
        master_blocker: false,
    };
    fleet::reserve(conn, &reservation)?;
    conn.execute(
        "UPDATE reservations SET manual = 1 WHERE ticket = ?1",
        [ticket.as_str()],
    )?;
    let summary = match provider {
        CloudProvider::Claude => format!("cloud launch {ticket}"),
        CloudProvider::Codex => format!("cloud launch {ticket} on codex"),
    };
    note(conn, actor, &summary, now)?;
    Ok(reservation)
}

/// The oldest live manual reservation for `machine` that has not been launched yet and whose
/// provider is one of `providers`, the providers the asking launcher can start. The caller runs
/// [`fleet::lapse`] first.
pub fn waiting(
    conn: &Connection,
    machine: &str,
    providers: &[CloudProvider],
) -> Result<Option<Reservation>> {
    type Row = (String, String, String, String, Option<String>);
    let mut statement = conn.prepare_cached(
        "SELECT ticket, session, expires_at, code, provider FROM reservations
         WHERE machine = ?1 AND manual = 1 AND launched_at IS NULL
         ORDER BY expires_at, ticket",
    )?;
    let rows = statement
        .query_map([machine], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<Row>>>()?;
    let found = rows
        .into_iter()
        .find(|row| CloudProvider::named(row.4.as_deref()).is_some_and(|p| providers.contains(&p)));
    let Some((ticket, session, expires_at, code, provider)) = found else {
        return Ok(None);
    };
    let invalid = |error: String| StoreError::Invalid(format!("manual reservation: {error}"));
    Ok(Some(Reservation {
        ticket: ticket.parse().map_err(|_| invalid(ticket.clone()))?,
        machine: MachineId::new(machine).map_err(|e| invalid(e.to_string()))?,
        session: SessionId::new(&session).map_err(|e| invalid(e.to_string()))?,
        expires_at: expires_at
            .parse()
            .map_err(|_| invalid(expires_at.clone()))?,
        code,
        provider,
        master_blocker: false,
    }))
}

/// The provider of the cloud machine `machine`'s live reservation of `ticket` that `code` names,
/// or of any live one when `code` is `None`. The outer `None` when there is no such
/// reservation; the inner one when its provider is a name this Ignite does not know.
pub fn provider_of(
    conn: &Connection,
    ticket: &TicketId,
    machine: &str,
    code: Option<&str>,
    now: Timestamp,
) -> Result<Option<Option<CloudProvider>>> {
    let provider: Option<Option<String>> = conn
        .query_row(
            "SELECT provider FROM reservations
             WHERE ticket = ?1 AND machine = ?2 AND (?3 IS NULL OR code = ?3) AND expires_at > ?4",
            params![ticket.as_str(), machine, code, now.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(provider.map(|name| CloudProvider::named(name.as_deref())))
}

/// Marks the manual launch of `ticket` as waiting behind the session cap, so that
/// [`mark_launched`] reports it when its session starts.
pub fn mark_waited(conn: &Connection, ticket: &TicketId) -> Result<()> {
    conn.execute(
        "UPDATE reservations SET waited_for_cap = 1 WHERE ticket = ?1",
        [ticket.as_str()],
    )?;
    Ok(())
}

/// Live manual launches for `machine` that have not been launched yet, oldest first.
pub fn waiting_queue(
    conn: &Connection,
    machine: &str,
    now: Timestamp,
) -> Result<Vec<WaitingCloudLaunch>> {
    let mut statement = conn.prepare_cached(
        "SELECT ticket, expires_at, provider FROM reservations
         WHERE machine = ?1 AND manual = 1 AND launched_at IS NULL AND expires_at > ?2
         ORDER BY expires_at, ticket",
    )?;
    let rows = statement
        .query_map(params![machine, now.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(ticket, expires_at, provider)| {
            let expires_at: Timestamp = expires_at
                .parse()
                .map_err(|e| StoreError::Invalid(format!("waiting launch expiry: {e}")))?;
            Ok(WaitingCloudLaunch {
                ticket: ticket
                    .parse()
                    .map_err(|e| StoreError::Invalid(format!("waiting launch ticket: {e}")))?,
                provider: CloudProvider::named(provider.as_deref()).unwrap_or_default(),
                since: expires_at.plus_seconds(-MANUAL_RESERVATION_SECONDS),
                expires_at,
            })
        })
        .collect()
}

/// Marks the reservation of `ticket` launched, so that dispatch does not give it out again.
/// Returns whether the launch had waited behind the session cap.
pub fn mark_launched(conn: &Connection, ticket: &TicketId, now: Timestamp) -> Result<bool> {
    let waited: Option<bool> = conn
        .query_row(
            "UPDATE reservations SET launched_at = ?2 WHERE ticket = ?1 RETURNING waited_for_cap",
            params![ticket.as_str(), now.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(waited.unwrap_or(false))
}

/// Keeps the reservation of `ticket` live until `until`, the expiry of the code just minted for
/// it, when it would lapse sooner. A lapsed reservation revokes the code
/// (`cloud_tokens::revoke_unheld`) and frees the ticket for another machine, and dispatch's
/// reservation lasts 10 minutes, less than a session needs to start and trade its code.
pub fn hold_until(conn: &Connection, ticket: &TicketId, until: Timestamp) -> Result<()> {
    conn.execute(
        "UPDATE reservations SET expires_at = ?2 WHERE ticket = ?1 AND expires_at < ?2",
        params![ticket.as_str(), until.to_string()],
    )?;
    Ok(())
}

/// Records in the change log that the manual launch of `ticket` lapsed unclaimed.
pub(super) fn lapsed(conn: &Connection, ticket: &str, now: Timestamp) -> Result<()> {
    note(
        conn,
        "ignite",
        &format!("cloud launch {ticket} lapsed unclaimed"),
        now,
    )
}

/// Adds an entry to the fleet's change log that changes no setting: it holds the current
/// settings, so the log's history of each setting is unbroken.
fn note(conn: &Connection, actor: &str, summary: &str, now: Timestamp) -> Result<()> {
    let settings = serde_json::to_string(&fleet_settings::settings(conn)?)
        .map_err(|error| StoreError::Invalid(format!("fleet settings: {error}")))?;
    conn.execute(
        "INSERT INTO fleet_changes (at, actor, summary, settings) VALUES (?1, ?2, ?3, ?4)",
        params![now.to_string(), actor, summary, settings],
    )?;
    Ok(())
}
