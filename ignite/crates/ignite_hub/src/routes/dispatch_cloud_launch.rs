//! The cloud launcher's routes on the private listener (see [`ignite_core::protocol::cloud`]).
//! Each answers only the machine that `[pool.cloud] launcher` names, with 403 to any other.
//!
//! - `POST /cloud/launches` turns the cloud's live reservation of a ticket, whether dispatch or
//!   the operator's `ignite fleet cloud launch` made it, into a [`CloudLaunch`]: it mints the
//!   ticket's one-time code and names the session's model tier and the hub's cloud listener,
//!   everything the launcher puts in the session's first prompt.
//! - `POST /cloud/sessions/release` gives back a ticket the launcher started a session for:
//!   the cloud's reservation of it, or the claim of the session's machine `cloud-<session>`,
//!   which no other route lets the launcher release since the claim is another machine's.
//! - `GET` and `PUT /cloud/routines/<tier>` read and record the routine a tier's sessions start
//!   from, kept in the hub setting `cloud.routines.<tier>` with the model it was made for.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use ignite_core::ids::{MachineId, SessionId};
use ignite_core::protocol::cloud::{
    CloudLaunch, CloudLaunchRequest, CloudRoutine, CloudSessionRelease, CloudSessionReleased,
    DEFAULT_TIER, LAUNCHES_ROUTE, RELEASE_ROUTE, ROUTINES_ROUTE,
};
use ignite_core::protocol::hub::{Release, ReleaseCause};
use ignite_core::time::Timestamp;
use ignite_store::hub::{cloud_launches, cloud_tokens, fleet, pins};

use super::families::routing::{CLOUD_MACHINE, Routing};
use super::machines::cloud::CLOUD_MACHINE_PREFIX;
use super::{Answer, Request, Response, failure, sql_failure, store_failure};

/// Answers a launcher route, or `None` for any other path.
pub fn handle(conn: &mut Connection, request: &Request, now: Timestamp) -> Option<Response> {
    let method = request.method.as_str();
    let path = request.path.as_str();
    let answer = if path == LAUNCHES_ROUTE {
        only(method, "POST").and_then(|()| launch(conn, request, now))
    } else if path == RELEASE_ROUTE {
        only(method, "POST").and_then(|()| release(conn, request, now))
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

/// The request's machine is the cloud's launcher. Returns the cloud's listener address, if
/// `[pool.cloud]` names one.
fn launcher(conn: &Connection, request: &Request) -> Result<Option<String>, Response> {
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
    Ok(cloud.listener)
}

/// `POST /cloud/launches`: mints the code of a ticket the cloud holds a live reservation of.
fn launch(conn: &mut Connection, request: &Request, now: Timestamp) -> Answer {
    let listener = launcher(conn, request)?;
    let body: CloudLaunchRequest = super::body(request)?;
    let Some(listener) = listener else {
        return Err(failure(
            409,
            "[pool.cloud] names no listener, so no cloud session could reach the hub",
        ));
    };
    let ticket = super::canonical(conn, &body.ticket)?;
    let live: i64 = conn
        .query_row(
            "SELECT count(*) FROM reservations
             WHERE ticket = ?1 AND machine = ?2 AND code = ?3 AND expires_at > ?4",
            params![
                ticket.as_str(),
                CLOUD_MACHINE,
                body.reservation,
                now.to_string()
            ],
            |row| row.get(0),
        )
        .map_err(sql_failure)?;
    if live == 0 {
        return Err(failure(
            409,
            &format!("the cloud holds no live reservation of {ticket} with that code"),
        ));
    }
    // A manual launch's reservation is given to the launcher until its code is minted.
    cloud_launches::mark_launched(conn, &ticket, now).map_err(|e| store_failure(&e))?;
    let tier = pins::model_labels(conn, ticket.as_str())
        .map_err(|e| store_failure(&e))?
        .tier
        .unwrap_or_else(|| DEFAULT_TIER.to_owned());
    let minted = cloud_tokens::mint_code(conn, &ticket, now).map_err(|e| store_failure(&e))?;
    cloud_launches::hold_until(conn, &ticket, minted.expires_at).map_err(|e| store_failure(&e))?;
    Ok(Response::json(
        200,
        &json!(CloudLaunch {
            ticket,
            tier,
            code: minted.code,
            code_expires_at: minted.expires_at,
            listener,
        }),
    ))
}

/// `POST /cloud/sessions/release`: drops the cloud's reservation of the ticket, or releases the
/// claim of the session's machine with the launcher's reason, as Ignite taking the ticket back.
fn release(conn: &mut Connection, request: &Request, now: Timestamp) -> Answer {
    launcher(conn, request)?;
    let body: CloudSessionRelease = super::body(request)?;
    let ticket = super::canonical(conn, &body.ticket)?;
    if let Some(session) = &body.session {
        let machine = format!("{CLOUD_MACHINE_PREFIX}{session}");
        let assignee: Option<String> = conn
            .query_row(
                "SELECT assignee FROM tickets
                 WHERE id = ?1 AND status = 'in_progress' AND machine = ?2",
                params![ticket.as_str(), machine],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_failure)?
            .flatten();
        if let Some(assignee) = assignee {
            let invalid = |e: &dyn std::fmt::Display| failure(500, &e.to_string());
            let release = Release {
                ticket,
                machine: MachineId::new(&machine).map_err(|e| invalid(&e))?,
                session: SessionId::new(&assignee).map_err(|e| invalid(&e))?,
                reason: body.reason,
                needs: None,
                branch: None,
                cause: ReleaseCause::TakenBack,
                recovery: None,
            };
            super::releasing::release(conn, &release, now)?;
            return Ok(released(true));
        }
    }
    let dropped = conn
        .execute(
            "DELETE FROM reservations WHERE ticket = ?1 AND machine = ?2",
            params![ticket.as_str(), CLOUD_MACHINE],
        )
        .map_err(sql_failure)?;
    Ok(released(dropped > 0))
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
