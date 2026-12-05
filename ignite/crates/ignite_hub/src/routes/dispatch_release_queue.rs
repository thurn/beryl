//! The release publication queue (see `ignite_core::protocol::hub::release_queue`).
//!
//! A cloud landing whose release verdict passed names its landed commit in [`Landed::release`].
//! The hub keeps that commit in the landed ticket's metadata under [`RELEASE_PENDING`], in the same
//! transaction that records the landing, so a landing the hub recorded never loses its queued
//! release. Each fleet daemon asks for the queue with `POST /releases/pending`, publishes each
//! commit with the landing's own rules, and reports it with `POST /releases/settled`, which
//! drops the key and comments on the ticket. Both routes take a registered machine's token, as
//! every other write here does. Cloud sessions use a listener of their own and cannot reach
//! them, so only a fleet machine, whose Git identity may push the release ref, settles a
//! release. A fleet landing moves the release ref with its own push, as before, so `/landed`
//! drops its `release` and queues nothing for it.

use std::collections::BTreeMap;

use rusqlite::{Connection, Transaction};
use serde_json::{Value, json};

use ignite_core::ids::{Commit, TicketId};
use ignite_core::protocol::hub::Landed;
use ignite_core::protocol::hub::release_queue::{
    PendingRelease, PendingReleases, RELEASE_PENDING, ReleaseOutcome, ReleaseSettled,
};
use ignite_core::protocol::tickets::{BatchRequest, Operation};
use ignite_core::time::Timestamp;
use ignite_store::hub::batch;

use super::{Answer, Response, apply_in, batch_result, load, sql_failure};

/// Queues the landed commit for the release ref when the landing names one. The commit must be
/// the last commit the landing recorded, the one pushed to `staging`; any other is ignored, so a
/// confused client cannot queue a commit that never landed.
pub(super) fn queue(tx: &mut Transaction, landed: &Landed, now: Timestamp) -> Result<(), Response> {
    let Some(commit) = &landed.release else {
        return Ok(());
    };
    if landed.work.commits.last() != Some(commit) {
        return Ok(());
    }
    let ops = vec![Operation::Update {
        id: landed.ticket.as_str().to_owned(),
        set: None,
        add_labels: Vec::new(),
        remove_labels: Vec::new(),
        set_meta: BTreeMap::from([(RELEASE_PENDING.to_owned(), json!(commit))]),
        unset_meta: Vec::new(),
    }];
    apply_in(tx, ops, &landed.session, &landed.machine, now).map(|_| ())
}

/// `POST /releases/pending`: every queued commit, oldest landing first, so a machine that
/// publishes them in order fast-forwards the release ref one landing at a time.
pub(super) fn pending(conn: &Connection) -> Answer {
    let mut statement = conn
        .prepare(
            "SELECT id, json_extract(metadata, '$.release_pending') FROM tickets \
             WHERE json_extract(metadata, '$.release_pending') IS NOT NULL \
             ORDER BY landed_at, id",
        )
        .map_err(sql_failure)?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(sql_failure)?;
    let mut pending = Vec::new();
    for row in rows {
        let (ticket, commit) = row.map_err(sql_failure)?;
        // A value that is not a ticket ID and a commit was not written by `queue`; skipping it
        // keeps one bad row from hiding the rest of the queue.
        if let (Ok(ticket), Ok(commit)) = (TicketId::new(ticket), Commit::new(commit)) {
            pending.push(PendingRelease { ticket, commit });
        }
    }
    Ok(Response::json(200, &json!(PendingReleases { pending })))
}

/// `POST /releases/settled`: forgets the queued commit and says on the ticket how it ended. A
/// ticket that no longer queues this commit, because another machine settled it first or the
/// report repeats, is left as it is.
pub(super) fn settled(conn: &mut Connection, settled: &ReleaseSettled, now: Timestamp) -> Answer {
    let id = settled.ticket.as_str();
    let ticket = load(conn, id)?;
    if ticket.metadata.get(RELEASE_PENDING).and_then(Value::as_str) != Some(settled.commit.as_str())
    {
        return Ok(Response::json(200, &json!({ "settled": false })));
    }
    let short = &settled.commit.as_str()[..settled.commit.as_str().len().min(9)];
    let text = match &settled.outcome {
        ReleaseOutcome::Published => format!(
            "{} confirmed that the release ref holds {short}, as this landing's passing release \
             checks allowed.",
            settled.machine
        ),
        ReleaseOutcome::Refused { reason } => format!(
            "{} did not publish {short} to the release ref, and nothing will: {reason}.",
            settled.machine
        ),
    };
    let request = BatchRequest {
        preconditions: Vec::new(),
        ops: vec![
            Operation::Update {
                id: id.to_owned(),
                set: None,
                add_labels: Vec::new(),
                remove_labels: Vec::new(),
                set_meta: BTreeMap::new(),
                unset_meta: vec![RELEASE_PENDING.to_owned()],
            },
            Operation::Comment {
                id: id.to_owned(),
                text,
            },
        ],
    };
    let machine = settled.machine.as_str();
    batch_result(batch::apply(conn, &request, machine, machine, now))?;
    Ok(Response::json(200, &json!({ "settled": true })))
}

#[cfg(test)]
#[path = "dispatch_release_queue_tests.rs"]
mod tests;
