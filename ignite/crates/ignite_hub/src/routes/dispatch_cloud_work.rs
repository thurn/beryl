//! The claim, landing and release of a cloud session (`POST /cloud/v1/claim`, `/landed` and
//! `/release`), which run the private routes' own handlers with the ticket, machine and session
//! that the session's work token names.
//!
//! A cloud session's ticket was reserved for the pseudo-machine `cloud` (see
//! `dispatch_cloud.rs`), and the session claims it as its own machine, `cloud-<session>`, with
//! the reservation's code, which the hub reads itself because the session never sees it.

use rusqlite::Connection;

use ignite_core::ids::{MachineId, SessionId, TicketId, TreeId};
use ignite_core::protocol::hub::{Claim, Landed, Release, ReleaseCause};
use ignite_core::protocol::tickets::Status;
use ignite_core::time::Timestamp;
use ignite_store::hub::fleet;

use super::families::routing::CLOUD_MACHINE;
use super::{Response, canonical, claim_reserved, conflict, failure, landed, load, store_failure};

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
/// work was saved to: the ref the hub pushed the session's last bundle to, if it sent one, and
/// `files` as the paths that work changes.
pub fn release_for_cloud(
    conn: &mut Connection,
    worker: &CloudWorker,
    reason: String,
    needs: Option<String>,
    saved: Option<String>,
    files: Vec<String>,
    now: Timestamp,
) -> Response {
    let release = Release {
        ticket: worker.ticket.clone(),
        machine: worker.machine.clone(),
        session: worker.session.clone(),
        reason,
        needs,
        branch: saved,
        files,
        cause: ReleaseCause::GaveUp,
        recovery: None,
    };
    super::releasing::release(conn, &release, now).unwrap_or_else(|response| response)
}
