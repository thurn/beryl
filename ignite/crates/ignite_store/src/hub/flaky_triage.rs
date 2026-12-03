//! The fleet shares one ordinary flaky-check investigation slot.

use rusqlite::{Connection, params};

use ignite_core::protocol::tickets::Ticket;
use ignite_core::time::Timestamp;

use crate::Result;

pub const CATEGORY: &str = "flaky-triage";

/// The fault category of the ticket for many checks that flaked at once on one machine.
pub const MACHINE_CATEGORY: &str = "machine-flaky";

pub fn is_batch(ticket: &Ticket) -> bool {
    ticket
        .metadata
        .get("ignite_fault")
        .and_then(|fault| fault["category"].as_str())
        == Some(CATEGORY)
}

/// A reservation occupies the slot until it expires or is replaced by a claim. Check this in
/// the same immediate transaction that reserves or claims a ticket.
pub fn slot_taken(conn: &Connection, now: Timestamp) -> Result<bool> {
    Ok(conn.query_row(
        "WITH busy(id) AS (
             SELECT id FROM tickets WHERE status = 'in_progress' AND status != 'closed'
             UNION ALL
             SELECT ticket FROM reservations WHERE expires_at > ?2
         )
         SELECT EXISTS (
             SELECT 1 FROM busy JOIN tickets t ON t.id = busy.id
             WHERE json_extract(t.metadata, '$.ignite_fault.category') = ?1
         )",
        params![CATEGORY, now.to_string()],
        |row| row.get(0),
    )?)
}

/// The open ticket that already covers `check`: one whose `ignite_checks` metadata lists it.
/// A flaky-triage batch still waiting for approval does not count, because new evidence for it
/// goes into the batch's own summary. A machine-fault ticket does not count either: it records
/// that the machine failed, and a later flake of one of its checks alone is a first record
/// against the check. The scan reads only tickets that are not closed, which
/// stay few, so the pass that runs every minute pays little for it.
pub fn covering_ticket(conn: &Connection, check: &str) -> Result<Option<String>> {
    let mut query = conn.prepare_cached(
        "SELECT t.id FROM tickets t
         WHERE t.status != 'closed'
           AND NOT (t.status = 'pending_approval'
                    AND json_extract(t.metadata, '$.ignite_fault.category') = ?2)
           AND json_extract(t.metadata, '$.ignite_fault.category') IS NOT ?3
           AND EXISTS (SELECT 1 FROM json_each(t.metadata, '$.ignite_checks') held
                       WHERE held.value = ?1)
         ORDER BY t.id LIMIT 1",
    )?;
    let mut rows = query.query(params![check, CATEGORY, MACHINE_CATEGORY])?;
    Ok(rows.next()?.map(|row| row.get(0)).transpose()?)
}
