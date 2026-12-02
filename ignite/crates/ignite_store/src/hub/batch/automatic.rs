//! Limits on the tickets Ignite files on its own ([`super::apply_automatic`] and
//! [`super::apply_automatic_in`]).
//!
//! On 2026-12-02 one upkeep pass filed 811 regression tickets, one for each switched-off check.
//! The step built its own creates and called `apply_automatic_in` once per check. It went around
//! the hub's grouping of regressions, which keeps at most [`OPEN_REGRESSION_TICKETS`] open and
//! adds further checks to them. That grouping lived only in the hub's regression filer, so any
//! other caller could skip it. The store now enforces both limits below on every automatic
//! create, whichever module asks for it:
//!
//! - A create labeled `regression` is refused while [`OPEN_REGRESSION_TICKETS`] tickets hold an
//!   open regression. The count is the one the hub's regression filer uses to decide between a
//!   new ticket and adding the check to an open one, so that filer never reaches this refusal.
//! - Any other new root ticket (ID letter `A`) is refused once [`ROOTS_PER_HOUR`] were created in
//!   the past hour. Incident and justiciar tickets have letters of their own and are exempt, so
//!   upkeep can still file the incident that reports the limit. Regression tickets are exempt
//!   because the first limit already bounds them, and a failing check must always get a ticket.
//!
//! A refusal is an error that names the limit. Upkeep logs a failed step and goes on with the
//! next one, and its filing-limit step reports a reached limit as an incident.

use rusqlite::{Connection, params};

use ignite_core::protocol::tickets::TicketFields;
use ignite_core::time::Timestamp;

use crate::Result;

/// How many tickets may hold an open regression at once. Further failing checks are added to
/// those tickets.
pub const OPEN_REGRESSION_TICKETS: usize = 3;

/// How many root tickets with the letter `A` Ignite may create in one rolling hour. The busiest
/// hour from 2026-11-17 to 2026-12-01 had 23, in a burst of related tickets. Most busy hours had
/// 12 or fewer.
pub const ROOTS_PER_HOUR: usize = 20;

/// The window [`ROOTS_PER_HOUR`] counts over.
pub const WINDOW_SECONDS: f64 = 3_600.0;

const REGRESSION_LABEL: &str = "regression";

/// Why an automatic create of a ticket with `fields` must be refused now, or `None`. `letter` is
/// the root ID letter the ticket would get, or `None` for a child ticket.
pub(super) fn refusal(
    conn: &Connection,
    fields: &TicketFields,
    letter: Option<char>,
    now: Timestamp,
) -> Result<Option<String>> {
    let regression = fields
        .labels
        .as_ref()
        .is_some_and(|labels| labels.iter().any(|label| label == REGRESSION_LABEL));
    if regression {
        let open = open_regression_tickets(conn)?;
        return Ok((open >= OPEN_REGRESSION_TICKETS).then(|| {
            format!(
                "Ignite may not file another regression ticket: {open} tickets already hold \
                 open regressions, and the limit is {OPEN_REGRESSION_TICKETS}. Add the check to \
                 one of them, as the hub's regression filer does."
            )
        }));
    }
    if letter != Some('A') {
        return Ok(None);
    }
    let recent = recent_roots(conn, now)?.len();
    Ok((recent >= ROOTS_PER_HOUR).then(|| {
        format!(
            "Ignite may not file another ticket on its own: it filed {recent} in the past hour, \
             and the limit is {ROOTS_PER_HOUR}. Group the findings onto fewer tickets."
        )
    }))
}

/// How many tickets that are not closed hold a regression row.
pub fn open_regression_tickets(conn: &Connection) -> Result<usize> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT r.ticket) FROM regressions r JOIN tickets t ON t.id = r.ticket
         WHERE t.status != 'closed'",
        [],
        |row| row.get(0),
    )?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

/// A root ticket Ignite filed on its own in the past [`WINDOW_SECONDS`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentRoot {
    pub id: String,
    pub created_by: String,
    pub title: String,
}

/// The root tickets with the letter `A` created in the [`WINDOW_SECONDS`] before `now`, oldest
/// first. Regression tickets are left out, as [`refusal`] leaves them out of its count.
pub fn recent_roots(conn: &Connection, now: Timestamp) -> Result<Vec<RecentRoot>> {
    let since = now.plus_seconds(-WINDOW_SECONDS).to_string();
    let mut select = conn.prepare_cached(
        "SELECT id, created_by, title FROM tickets
         WHERE id GLOB 'A*' AND instr(id, '.') = 0 AND created_at > ?1
           AND NOT EXISTS (SELECT 1 FROM json_each(tickets.labels) WHERE value = ?2)
         ORDER BY created_at, id",
    )?;
    let roots = select
        .query_map(params![since, REGRESSION_LABEL], |row| {
            Ok(RecentRoot {
                id: row.get(0)?,
                created_by: row.get(1)?,
                title: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(roots)
}
