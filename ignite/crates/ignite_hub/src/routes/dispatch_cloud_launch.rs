//! The cloud launcher's routes on the private listener (see [`ignite_core::protocol::cloud`]).
//! Each answers only the machine that `[pool.cloud] launcher` names, with 403 to any other.
//!
//! - `POST /cloud/launches` turns the cloud's live reservation of a ticket, whether dispatch or
//!   the operator's `ignite fleet cloud launch` made it, into a [`CloudLaunch`]: it mints the
//!   ticket's one-time code and names the session's model tier and the hub's cloud listener,
//!   everything the launcher puts in the session's first prompt. The request's provider must
//!   be the reservation's. A Codex request names the native thread the launcher already
//!   prewarmed, and the code is bound to that thread when it is minted, so no other session
//!   can be registered on it.
//! - `POST /cloud/sessions/release` gives back a ticket the launcher started a session for:
//!   the cloud's reservation of it, or the claim of the session's machine `cloud-<session>`,
//!   which no other route lets the launcher release since the claim is another machine's. The
//!   hub makes that claim when the session is registered, so a session that never ran
//!   `ignite start` is released with [`ReleaseCause::NotStarted`], which is not counted against
//!   the ticket.
//! - `GET` and `PUT /cloud/routines/<tier>` read and record the routine a tier's sessions start
//!   from, kept in the hub setting `cloud.routines.<tier>` with the model it was made for.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::json;

use ignite_core::config::CloudPool;
use ignite_core::ids::{CloudSessionId, MachineId, SessionId, TicketId};
use ignite_core::protocol::cloud::{
    CloudLaunch, CloudLaunchRequest, CloudProvider, CloudRoutine, CloudSessionRelease,
    CloudSessionReleased, DEFAULT_TIER, LAUNCHES_ROUTE, RELEASE_ROUTE, ROUTINES_ROUTE,
};
use ignite_core::protocol::hub::{Release, ReleaseCause};
use ignite_core::protocol::tickets::{BatchRequest, Operation};
use ignite_core::time::Timestamp;
use ignite_store::hub::{batch, cloud_launches, cloud_tokens, fleet, pins};

use super::families::routing::{CLOUD_MACHINE, Routing};
use super::machines::cloud::CLOUD_MACHINE_PREFIX;
use super::{Answer, Request, Response, failure, sql_failure, store_failure};
use crate::staging_landings::{StagingCheck, StagingRepo, close_if_landed};

/// Answers a launcher route, or `None` for any other path.
pub fn handle(conn: &mut Connection, request: &Request, now: Timestamp) -> Option<Response> {
    handle_with_staging(conn, request, None, now)
}

/// Like [`handle`], also checking `staging` for already-landed commits before releasing a
/// claimed ticket.
pub fn handle_with_staging(
    conn: &mut Connection,
    request: &Request,
    staging: Option<&StagingRepo>,
    now: Timestamp,
) -> Option<Response> {
    let method = request.method.as_str();
    let path = request.path.as_str();
    let answer = if path == LAUNCHES_ROUTE {
        only(method, "POST").and_then(|()| launch(conn, request, now))
    } else if path == RELEASE_ROUTE {
        only(method, "POST").and_then(|()| release(conn, request, staging, now))
    } else {
        let tier = path
            .strip_prefix(ROUTINES_ROUTE)
            .filter(|tier| !tier.is_empty() && !tier.contains('/'))?;
        match method {
            "GET" => routine(conn, request, tier),
            "PUT" => set_routine(conn, request, tier),
            _ => Err(failure(405, "use GET or PUT for a tier's routine")),
        }
    };
    Some(answer.unwrap_or_else(|refusal| refusal))
}

fn only(method: &str, wanted: &str) -> Result<(), Response> {
    if method == wanted {
        Ok(())
    } else {
        Err(failure(405, &format!("use {wanted} for this route")))
    }
}

/// The request's machine is the cloud's launcher. Returns the cloud's settings.
fn launcher(conn: &Connection, request: &Request) -> Result<CloudPool, Response> {
    let Some(writer) = &request.writer else {
        return Err(failure(401, "Missing or unknown token"));
    };
    let routing = Routing::load(conn).map_err(|e| store_failure(&e))?;
    let Some(cloud) = routing.cloud else {
        return Err(failure(404, "no [pool.cloud] is configured"));
    };
    let name = fleet::dispatch_capabilities(conn, writer.machine.as_str())
        .map_err(|e| store_failure(&e))?
        .map_or_else(|| writer.machine.to_string(), |(name, _, _)| name);
    if !name.eq_ignore_ascii_case(&cloud.launcher) {
        return Err(failure(
            403,
            &format!("only {} launches cloud sessions", cloud.launcher),
        ));
    }
    Ok(cloud)
}

/// `POST /cloud/launches`: mints the code of a ticket the cloud holds a live reservation of, for
/// a launch of the reservation's provider. Every refusal comes before the code is minted.
fn launch(conn: &mut Connection, request: &Request, now: Timestamp) -> Answer {
    let cloud = launcher(conn, request)?;
    let body: CloudLaunchRequest = super::body(request)?;
    let Some(listener) = cloud.listener.clone() else {
        return Err(failure(
            409,
            "[pool.cloud] names no listener, so no cloud session could reach the hub",
        ));
    };
    let ticket = super::canonical(conn, &body.ticket)?;
    let reserved =
        cloud_launches::provider_of(conn, &ticket, CLOUD_MACHINE, Some(&body.reservation), now)
            .map_err(|e| store_failure(&e))?;
    let Some(reserved) = reserved else {
        return Err(failure(
            409,
            &format!("the cloud holds no live reservation of {ticket} with that code"),
        ));
    };
    if reserved != Some(body.provider) {
        let reserved = reserved.map_or("an unknown provider", CloudProvider::as_str);
        return Err(failure(
            409,
            &format!(
                "{ticket} is reserved for {reserved}, not {}",
                body.provider.as_str()
            ),
        ));
    }
    let session = launched_session(&cloud, &body)?;
    let mut tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    // A manual launch's reservation is given to the launcher until its code is minted.
    let waited = cloud_launches::mark_launched(&tx, &ticket, now).map_err(|e| store_failure(&e))?;
    let tier = pins::model_labels(&tx, ticket.as_str())
        .map_err(|e| store_failure(&e))?
        .tier
        .unwrap_or_else(|| DEFAULT_TIER.to_owned());
    let minted = cloud_tokens::mint_code(&tx, &ticket, now).map_err(|e| store_failure(&e))?;
    if let Some(session) = session {
        cloud_tokens::register_session(&tx, &ticket, session, now)
            .map_err(|e| store_failure(&e))?;
    }
    cloud_launches::hold_until(&tx, &ticket, minted.expires_at).map_err(|e| store_failure(&e))?;
    if waited {
        let comment = match session {
            Some(id) => format!("Cloud launch started (session {id})."),
            None => "Cloud launch started.".to_owned(),
        };
        let batch = BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Comment {
                id: ticket.to_string(),
                text: comment,
            }],
        };
        batch::apply_in(&mut tx, &batch, &cloud.launcher, CLOUD_MACHINE, now)
            .map_err(|e| store_failure(&e))?;
    }
    tx.commit().map_err(sql_failure)?;
    Ok(Response::json(
        200,
        &json!(CloudLaunch {
            ticket,
            tier,
            code: minted.code,
            code_expires_at: minted.expires_at,
            listener,
            provider: body.provider,
        }),
    ))
}

/// The session a launch names, checked against its provider: a Codex launch must name a native
/// thread's UUID, and needs a driver this Ignite can run; a Claude launch starts its session
/// later and may name none but a `cse_` one.
fn launched_session<'a>(
    cloud: &CloudPool,
    body: &'a CloudLaunchRequest,
) -> Result<Option<&'a ignite_core::ids::CloudSessionId>, Response> {
    match body.provider {
        CloudProvider::Codex => {
            if let Err(reason) = cloud.codex_driver() {
                return Err(failure(
                    503,
                    &format!("Codex sessions are unavailable: {reason}"),
                ));
            }
            match &body.session {
                Some(thread) if thread.is_codex_thread() => Ok(Some(thread)),
                _ => Err(failure(
                    409,
                    "a Codex launch names the native thread it prewarmed, by its UUID",
                )),
            }
        }
        CloudProvider::Claude => match &body.session {
            Some(session) if session.is_codex_thread() => Err(failure(
                409,
                &format!("{session} is a Codex thread, not a Claude session"),
            )),
            _ => Ok(None),
        },
    }
}

/// `POST /cloud/sessions/release`: drops the cloud's reservation of the ticket, or releases the
/// claim of the session's machine with the launcher's reason, as Ignite taking the ticket back.
///
/// A session sends its committed work to the ticket's saved-work ref as it goes, so one that
/// went silent may have left work there. When its work token pushed a bundle, the release
/// records the ref the launcher names as the ticket's saved work, as the session's own release
/// would, and the note says where the work is, so the next worker resumes from it.
fn release(
    conn: &mut Connection,
    request: &Request,
    staging: Option<&StagingRepo>,
    now: Timestamp,
) -> Answer {
    launcher(conn, request)?;
    let body: CloudSessionRelease = super::body(request)?;
    let ticket = super::canonical(conn, &body.ticket)?;
    if body.reservation_only {
        let session = body
            .session
            .ok_or_else(|| failure(400, "a reservation-only release names its session"))?;
        let dropped = release_reservation(conn, &ticket, &session, now)?;
        if dropped {
            return Ok(released(true));
        }
        return release_unstarted(conn, &ticket, &session, body.reason, now).map(released);
    }
    if let Some(session) = &body.session {
        let machine = format!("{CLOUD_MACHINE_PREFIX}{session}");
        let held: Option<(Option<String>, bool)> = conn
            .query_row(
                "SELECT assignee, tree IS NOT NULL FROM tickets
                 WHERE id = ?1 AND status = 'in_progress' AND machine = ?2",
                params![ticket.as_str(), machine],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(sql_failure)?;
        if let Some((Some(assignee), started)) = held {
            let invalid = |e: &dyn std::fmt::Display| failure(500, &e.to_string());
            let machine_id = MachineId::new(&machine).map_err(|e| invalid(&e))?;
            let session_id = SessionId::new(&assignee).map_err(|e| invalid(&e))?;
            if let Some(repo) = staging {
                let mut check = StagingCheck::new(repo);
                if close_if_landed(conn, &mut check, &ticket, &machine_id, &session_id, now)
                    .map_err(|e| failure(502, &e.to_string()))?
                {
                    return Ok(released(false));
                }
            }
            let saved = match body.saved {
                Some(saved)
                    if cloud_tokens::session_bundle_pushed(conn, &ticket, session)
                        .map_err(|e| store_failure(&e))? =>
                {
                    Some(saved)
                }
                _ => None,
            };
            let reason = match &saved {
                Some(saved) => format!(
                    "{} Its last committed work, sent after an `ignite check` or a refused \
                     landing, is saved in {saved}, and `ignite start` resumes from it.",
                    body.reason.trim_end()
                ),
                None => body.reason,
            };
            let release = Release {
                ticket,
                machine: machine_id,
                session: session_id,
                reason,
                needs: None,
                branch: saved,
                // The hub did not diff the bundle it pushed, so the ticket keeps whatever saved
                // files an earlier release recorded.
                files: Vec::new(),
                saved_commits: None,
                // The hub claimed the ticket when the session launched. A session that never
                // ran `ignite start` failed to start, which says nothing about the ticket.
                cause: if started {
                    ReleaseCause::TakenBack
                } else {
                    ReleaseCause::NotStarted
                },
                recovery: None,
                hold: None,
            };
            super::releasing::release(conn, &release, now)?;
            return Ok(released(true));
        }
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    let dropped = tx
        .execute(
            "DELETE FROM reservations WHERE ticket = ?1 AND machine = ?2",
            params![ticket.as_str(), CLOUD_MACHINE],
        )
        .map_err(sql_failure)?;
    if dropped > 0 {
        tx.execute(
            "UPDATE cloud_tokens SET revoked_at = ?2
             WHERE ticket = ?1 AND scope IN ('code', 'work') AND revoked_at IS NULL
               AND NOT (scope = 'code' AND used_at IS NOT NULL)",
            params![ticket.as_str(), now.to_string()],
        )
        .map_err(sql_failure)?;
    }
    tx.commit().map_err(sql_failure)?;
    Ok(released(dropped > 0))
}

/// Gives back the ticket the hub claimed for `session` at its launch, while the session has not
/// yet run `ignite start`, and revokes the session's credentials. Returns whether it did: a
/// session that has started keeps its ticket.
fn release_unstarted(
    conn: &mut Connection,
    ticket: &TicketId,
    session: &CloudSessionId,
    reason: String,
    now: Timestamp,
) -> Result<bool, Response> {
    let machine = format!("{CLOUD_MACHINE_PREFIX}{session}");
    let assignee: Option<String> = conn
        .query_row(
            "SELECT assignee FROM tickets
             WHERE id = ?1 AND status = 'in_progress' AND machine = ?2 AND tree IS NULL",
            params![ticket.as_str(), machine],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_failure)?
        .flatten();
    let Some(assignee) = assignee else {
        return Ok(false);
    };
    let invalid = |e: &dyn std::fmt::Display| failure(500, &e.to_string());
    let release = Release {
        ticket: ticket.clone(),
        machine: MachineId::new(&machine).map_err(|e| invalid(&e))?,
        session: SessionId::new(&assignee).map_err(|e| invalid(&e))?,
        reason,
        needs: None,
        branch: None,
        files: Vec::new(),
        saved_commits: None,
        cause: ReleaseCause::NotStarted,
        recovery: None,
        hold: None,
    };
    super::releasing::release(conn, &release, now)?;
    conn.execute(
        "UPDATE cloud_tokens SET revoked_at = ?3
         WHERE ticket = ?1 AND session = ?2 AND scope IN ('code', 'work') AND revoked_at IS NULL",
        params![ticket.as_str(), session.as_str(), now.to_string()],
    )
    .map_err(sql_failure)?;
    Ok(true)
}

/// End the matching pre-claim launch and its credentials in one transaction. A new reservation
/// of this ticket may already exist, so the launch code has to belong to this reservation.
/// Returns whether it dropped the reservation.
fn release_reservation(
    conn: &mut Connection,
    ticket: &TicketId,
    session: &CloudSessionId,
    now: Timestamp,
) -> Result<bool, Response> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    let dropped = tx
        .execute(
            "DELETE FROM reservations
         WHERE ticket = ?1 AND machine = ?2 AND launched_at IS NOT NULL
           AND EXISTS (SELECT 1 FROM cloud_tokens
                       WHERE ticket = ?1 AND session = ?3 AND scope = 'code'
                         AND revoked_at IS NULL AND created_at = reservations.launched_at)",
            params![ticket.as_str(), CLOUD_MACHINE, session.as_str()],
        )
        .map_err(sql_failure)?;
    if dropped > 0 {
        tx.execute(
            "UPDATE cloud_tokens SET revoked_at = ?3
             WHERE ticket = ?1 AND session = ?2 AND scope IN ('code', 'work')
               AND revoked_at IS NULL",
            params![ticket.as_str(), session.as_str(), now.to_string()],
        )
        .map_err(sql_failure)?;
    }
    tx.commit().map_err(sql_failure)?;
    Ok(dropped > 0)
}

fn released(released: bool) -> Response {
    Response::json(200, &json!(CloudSessionReleased { released }))
}

/// `GET /cloud/routines/<tier>`.
fn routine(conn: &Connection, request: &Request, tier: &str) -> Answer {
    launcher(conn, request)?;
    match cloud_tokens::routine(conn, tier).map_err(|e| store_failure(&e))? {
        Some(routine) => Ok(Response::json(200, &json!(routine))),
        None => Err(failure(404, &format!("no routine is stored for {tier}"))),
    }
}

/// `PUT /cloud/routines/<tier>`: a [`CloudRoutine`] that replaces the tier's routine.
fn set_routine(conn: &Connection, request: &Request, tier: &str) -> Answer {
    launcher(conn, request)?;
    let routine: CloudRoutine = super::body(request)?;
    cloud_tokens::set_routine(conn, tier, &routine).map_err(|e| store_failure(&e))?;
    Ok(Response::json(200, &json!(routine)))
}

#[cfg(test)]
#[path = "dispatch_cloud_launch_tests.rs"]
mod tests;
