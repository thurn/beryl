//! The claim, landing, release and close of a cloud session (`POST /cloud/v1/claim`, `/landed`,
//! `/release` and `/close`), which run the private routes' own handlers with the ticket, machine and session
//! that the session's work token names.
//!
//! A cloud session's ticket was reserved for the pseudo-machine `cloud` (see
//! `dispatch_cloud.rs`), and the session claims it as its own machine, `cloud-<session>`, with
//! the reservation's code, which the hub reads itself because the session never sees it.
//!
//! The hub claims the ticket for the session when the launcher registers the session it started
//! ([`claim_at_launch`]), so the ticket is in progress from the launch. A fresh container needs
//! minutes to clone the repository and build Ignite before the session runs `ignite start`, and
//! until then the ticket looked open and unworked although a session was starting on it. The
//! session's own claim then finds the ticket held and records the tree it works in. Until it
//! does, the launcher still treats the session as not having claimed (see `open_sessions`).

use rusqlite::{Connection, TransactionBehavior};
use serde_json::{Value, json};

use ignite_core::ids::{CloudSessionId, MachineId, SessionId, TicketId, TreeId};
use ignite_core::protocol::cloud::CloudRelease;
use ignite_core::protocol::hub::{Claim, Close, Landed, Release, ReleaseCause};
use ignite_core::protocol::tickets::{Operation, Status};
use ignite_core::time::Timestamp;
use ignite_store::hub::fleet;

use super::families::routing::CLOUD_MACHINE;
use super::machines::cloud::CLOUD_MACHINE_PREFIX;
use super::{
    Response, apply_in, canonical, claim_reserved, conflict, failure, landed, load, set_columns,
    sql_failure, store_failure,
};

/// Who a cloud route acts as: the token's ticket, the session's machine and the session.
pub struct CloudWorker {
    pub ticket: TicketId,
    pub machine: MachineId,
    pub session: SessionId,
}

/// Claims the worker's ticket in `tree` from the cloud's reservation and answers its
/// `TicketBrief`. A claim the session already holds answers the same brief again; a ticket with
/// no live reservation for `cloud` answers 409.
pub fn claim_for_cloud(
    conn: &mut Connection,
    worker: &CloudWorker,
    tree: TreeId,
    now: Timestamp,
) -> Response {
    let id = worker.ticket.as_str();
    let answer = (|| {
        let ticket = load(conn, id)?;
        let held = ticket.status == Status::InProgress
            && ticket.assignee.as_deref() == Some(worker.session.as_str());
        let code = match fleet::reservation_of(conn, id).map_err(|e| store_failure(&e))? {
            Some((machine, code, _)) if machine == CLOUD_MACHINE => Some(code),
            _ if held => None,
            _ => {
                return Err(conflict(
                    &format!("{id} has no live reservation for the cloud"),
                    Some(&ticket),
                ));
            }
        };
        if held && ticket.tree.is_none() {
            // The hub claimed the ticket when the session launched; this is the session's own
            // claim, which says where it works.
            set_columns(
                conn,
                id,
                worker.session.as_str(),
                &[("tree", Value::from(tree.as_str()))],
                now,
            )
            .map_err(|e| store_failure(&e))?;
        }
        let claim = Claim {
            ticket: worker.ticket.clone(),
            machine: worker.machine.clone(),
            session: worker.session.clone(),
            tree,
            code,
        };
        claim_reserved(conn, &claim, CLOUD_MACHINE, now)
    })();
    answer.unwrap_or_else(|response| response)
}

/// Records the landing in `body` of the worker's ticket. The body's ticket, machine and session
/// must be the worker's (400 otherwise). The session takes no successor, since a cloud session
/// works one ticket, so ordinary dispatch offers the next ticket of its chain.
pub fn land_for_cloud(
    conn: &mut Connection,
    worker: &CloudWorker,
    mut body: Landed,
    now: Timestamp,
    test_paths: &[String],
) -> Response {
    let answer = (|| {
        body.ticket = canonical(conn, &body.ticket)?;
        if body.ticket != worker.ticket
            || body.machine != worker.machine
            || body.session != worker.session
        {
            return Err(failure(
                400,
                "a cloud landing names the token's own ticket, machine and session",
            ));
        }
        body.defer_successor = true;
        landed(conn, &body, now, test_paths)
    })();
    answer.unwrap_or_else(|response| response)
}

/// Gives the worker's ticket back as the worker's own release, with `saved` as the branch its
/// work was saved to: the ref the hub pushed the session's last bundle to, if it sent one. The
/// session's `release` says why, what the ticket needs and which paths the saved work changes.
pub fn release_for_cloud(
    conn: &mut Connection,
    worker: &CloudWorker,
    release: CloudRelease,
    saved: Option<String>,
    now: Timestamp,
) -> Response {
    // The session says why it gives the ticket back. Until it did, every cloud release was
    // recorded as `GaveUp`: in a landings freeze, a session whose `ignite land` was refused
    // released the finished work, and dispatch offered it to the next cloud session at once
    // because no landing retry was recorded. Only the causes a session finds for itself are
    // honoured; any other (one that names Ignite or the operator ending the work) is read as
    // giving up, so a session cannot keep its release from being counted.
    let cause = match release.cause {
        cause @ (ReleaseCause::LandingFreeze | ReleaseCause::CloudEnvironment) => cause,
        _ => ReleaseCause::GaveUp,
    };
    let release = Release {
        ticket: worker.ticket.clone(),
        machine: worker.machine.clone(),
        session: worker.session.clone(),
        reason: release.reason,
        needs: release.needs,
        branch: saved,
        files: release.files,
        saved_commits: None,
        cause,
        recovery: None,
        hold: release.hold,
    };
    super::releasing::release(conn, &release, now).unwrap_or_else(|response| response)
}

/// Closes the worker's ticket, which needs no landing, with `reason` as the note, through the
/// fleet's own close (`ignite close`), so it is refused as a fleet close is, for example while a
/// regression ticket blocks closing. `ticket` is what the session asked to close, and must be
/// the worker's own (400 otherwise). Closing frees the worker, and revokes the work token through
/// the trigger that ends a ticket's cloud work when it closes.
pub fn close_for_cloud(
    conn: &mut Connection,
    worker: &CloudWorker,
    ticket: &TicketId,
    reason: String,
    now: Timestamp,
) -> Response {
    let answer = (|| {
        if canonical(conn, ticket)? != worker.ticket {
            return Err(failure(
                400,
                &format!(
                    "a cloud session closes only its own ticket, {}",
                    worker.ticket
                ),
            ));
        }
        let close = Close {
            ticket: worker.ticket.clone(),
            machine: worker.machine.clone(),
            session: worker.session.clone(),
            reason,
        };
        super::close(conn, &close, now)
    })();
    answer.unwrap_or_else(|response| response)
}

/// Claims `ticket` for the cloud session `session` that the launcher has just started and
/// registered, taking the cloud's live reservation in the same transaction, so the ticket is in
/// progress from the launch. Returns false, changing nothing, when the cloud holds no live
/// reservation of it. A second call for the same session finds the claim made and returns true.
pub fn claim_at_launch(
    conn: &mut Connection,
    ticket: &TicketId,
    session: &CloudSessionId,
    now: Timestamp,
) -> Result<bool, Response> {
    let invalid = |e: &dyn std::fmt::Display| failure(500, &e.to_string());
    let machine =
        MachineId::new(format!("{CLOUD_MACHINE_PREFIX}{session}")).map_err(|e| invalid(&e))?;
    let session_id = SessionId::new(session.as_str()).map_err(|e| invalid(&e))?;
    let id = ticket.as_str();
    let mut tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    fleet::lapse(&tx, now).map_err(|e| store_failure(&e))?;
    let current = load(&tx, id)?;
    if current.status == Status::InProgress && current.assignee.as_deref() == Some(session.as_str())
    {
        return Ok(true);
    }
    let provider = match fleet::reservation_of(&tx, id).map_err(|e| store_failure(&e))? {
        Some((reserved_for, _, provider)) if reserved_for == CLOUD_MACHINE => provider,
        _ => return Ok(false),
    };
    fleet::release_reservation(&tx, id).map_err(|e| store_failure(&e))?;
    let ops = vec![Operation::Claim { id: id.to_owned() }];
    apply_in(&mut tx, ops, &session_id, &machine, now)?;
    set_columns(
        &tx,
        id,
        session.as_str(),
        &[
            ("session", Value::from(session.as_str())),
            ("provider", json!(provider)),
        ],
        now,
    )
    .map_err(|e| store_failure(&e))?;
    tx.commit().map_err(sql_failure)?;
    Ok(true)
}
