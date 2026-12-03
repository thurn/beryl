//! Dropping the assignee of a reopened ticket.
//!
//! A closed ticket keeps the session that closed it as its assignee. `claim` refuses a ticket
//! that names another session, and dispatch offers no ticket with an assignee, so a reopened
//! ticket that still names one can never be worked. Reopening now drops the assignee (`reopen`
//! and `update` in `ignite_store::hub::batch`), but a ticket reopened before that change, or by
//! writes that set the status and the assignee apart, stays stuck until something clears it.
//! On 2026-12-03 a landing reverted under a freeze was reopened by hand with its landing session
//! still assigned, and its finished work and the five tickets waiting on it sat for seven hours.
//! Upkeep clears every such assignee on each pass. A ticket that its session deferred while
//! holding it is left alone: its last status change came from `in_progress`, and the session
//! still releases it.

use rusqlite::{Connection, TransactionBehavior};

use ignite_core::protocol::tickets::{BatchRequest, Operation, TicketFields};
use ignite_core::time::Timestamp;
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::{Result, StoreError};

use super::filing::UPKEEP;

/// Drops the assignee of every open ticket whose last status change reopened it from `closed`;
/// returns their IDs.
pub fn drop_assignees(conn: &mut Connection, now: Timestamp) -> Result<Vec<String>> {
    let mut tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let held: Vec<String> = tx
        .prepare(
            "SELECT id FROM tickets t WHERE status = 'open' AND assignee IS NOT NULL
             AND (SELECT json_extract(h.change, '$.status[0]') FROM history h
                  WHERE h.ticket = t.id AND json_extract(h.change, '$.status') IS NOT NULL
                  ORDER BY h.seq DESC LIMIT 1) = 'closed'
             ORDER BY id",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if held.is_empty() {
        return Ok(held);
    }
    let request = BatchRequest {
        preconditions: Vec::new(),
        ops: held
            .iter()
            .map(|id| Operation::Update {
                id: id.clone(),
                set: Some(TicketFields {
                    assignee: Some(None),
                    ..TicketFields::default()
                }),
                add_labels: Vec::new(),
                remove_labels: Vec::new(),
                set_meta: std::collections::BTreeMap::default(),
                unset_meta: Vec::new(),
            })
            .collect(),
    };
    if let BatchOutcome::Conflict(conflict) =
        batch::apply_automatic_in(&mut tx, &request, UPKEEP.actor, UPKEEP.machine, now)?
    {
        return Err(StoreError::Invalid(format!(
            "dropping the assignees of reopened tickets: {conflict:?}"
        )));
    }
    tx.commit()?;
    Ok(held)
}
