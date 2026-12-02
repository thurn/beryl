//! The improvement share of one machine's hand-offs: whether improvement tickets are due on it,
//! and which unit's largest saving goes first.

use rusqlite::Connection;

use ignite_core::config::Improvement;
use ignite_core::dispatch::TicketKind;
use ignite_core::shares::{self, Unit};
use ignite_store::Result;
use ignite_store::hub::tickets;

use crate::rules;

/// `None` when improvements have their share of the machine's recent hand-offs, and otherwise
/// the unit whose largest saving goes first: the one after the last improvement's unit.
pub(super) fn improvements_due(conn: &Connection, machine: &str) -> Result<Option<Unit>> {
    let config = Improvement::default();
    let recent = taken_handoffs(conn, machine, config.window)?;
    let kinds: Vec<TicketKind> = recent
        .iter()
        .rev()
        .map(|(_, kind)| match kind.as_str() {
            "improvement" => TicketKind::Improvement,
            "regression" => TicketKind::Regression,
            _ => TicketKind::Ordinary,
        })
        .collect();
    let share = shares::improvement_share(rules::backlog::ratios(conn)?.fraction, &config);
    if !shares::improvements_due(&kinds, share, &config) {
        return Ok(None);
    }
    let mut last = None;
    if let Some((ticket, _)) = recent.iter().find(|(_, kind)| kind == "improvement") {
        last = tickets::load(conn, ticket)?
            .and_then(|ticket| ticket.saving)
            .and_then(|saving| Unit::parse(&saving.unit));
    }
    Ok(Some(shares::first_unit(last)))
}

/// The last `n` hand-offs to a machine that were not regressions and whose reservation did not
/// lapse, newest first, as `(ticket, kind)`: the improvement share is a share of these. A
/// hand-off counts while its reservation stands, and once the machine has claimed the ticket
/// since; a reservation that lapsed unclaimed was never work, so it does not count.
fn taken_handoffs(conn: &Connection, machine: &str, n: u32) -> Result<Vec<(String, String)>> {
    let mut statement = conn.prepare(
        "SELECT h.ticket, h.kind FROM handoffs h
         WHERE h.machine = ?1 AND h.kind != 'regression'
           AND (EXISTS (SELECT 1 FROM reservations r
                        WHERE r.ticket = h.ticket AND r.machine = h.machine)
                OR EXISTS (SELECT 1 FROM tickets t
                           WHERE t.id = h.ticket AND t.machine = h.machine
                             AND t.claimed_at >= h.at))
         ORDER BY h.seq DESC LIMIT ?2",
    )?;
    let rows = statement
        .query_map(rusqlite::params![machine, i64::from(n)], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(rows)
}
