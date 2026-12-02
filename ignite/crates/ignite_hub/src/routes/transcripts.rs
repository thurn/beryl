//! The transcript digest routes of CLI mode (see "CLI mode" in `docs/ignite.md`):
//!
//! - `POST /transcripts/append` stores the digest lines a registered machine's daemon sends,
//!   keyed by session, turn and index, so sending a line twice stores it once;
//! - `GET /transcripts/<session>?after=<seq>&wait=<seconds>` answers the lines stored after
//!   `seq`. With `wait`, the request is held open until such a line exists or the wait ends, the
//!   way `GET /feed` waits (see `feed`): it sleeps on the same condition variable, which every
//!   append wakes, and takes one of the same [`feed::MAX_WAITERS`] places. The session page
//!   keeps one such request open, so a line shows as soon as the hub stores it.
//!
//! `<session>` may also be a ticket ID, which answers the lines of the last session that worked it.
//!
//! A transcript can hold secrets, so both routes answer only on the private listener. The public
//! read-only copy answers 404 for them, as it does for the dashboard's session page. Only the
//! tailnet reaches the private listener, so there a request may wait without a token, as the
//! feed's may.

use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde_json::json;

use ignite_core::protocol::cli::{TranscriptAppend, TranscriptAppendReply, TranscriptPage};
use ignite_core::time::Timestamp;
use ignite_store::hub::transcripts;

use super::feed::{self, Waiter};
use super::{Request, Response};

/// The response if this module owns the request's path. `private` says the request came on the
/// private listener.
pub fn handle(
    conn: &mut Connection,
    request: &Request,
    private: bool,
    now: Timestamp,
) -> Option<Response> {
    let rest = request.path.strip_prefix("/transcripts/")?;
    if !private {
        return Some(failure(404, "Unknown route"));
    }
    if rest == "append" {
        return Some(if request.method == "POST" {
            append(conn, request, now)
        } else {
            failure(405, "use POST for /transcripts/append")
        });
    }
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    if request.method != "GET" {
        return Some(failure(405, "use GET for /transcripts/<session>"));
    }
    Some(page(conn, request, rest))
}

fn append(conn: &Connection, request: &Request, now: Timestamp) -> Response {
    let Some(writer) = &request.writer else {
        return failure(401, "writes need a registered machine's token");
    };
    let body: TranscriptAppend = match serde_json::from_slice(&request.body) {
        Ok(body) => body,
        Err(error) => return failure(400, &format!("invalid transcript lines: {error}")),
    };
    if body.machine != writer.machine {
        return failure(403, "the token belongs to another machine");
    }
    if let Err(error) = transcripts::record_sessions(conn, &body.sessions, now) {
        return failure(500, &error.to_string());
    }
    match transcripts::append(conn, &body.machine, &body.lines, now) {
        Ok(stored) => Response::json(200, &json!(TranscriptAppendReply { stored })),
        Err(error) => failure(500, &error.to_string()),
    }
}

fn page(conn: &Connection, request: &Request, session: &str) -> Response {
    let id = match resolve(conn, session) {
        Ok(Ok(id)) => id,
        Ok(Err(response)) => return response,
        Err(error) => return failure(500, &error.to_string()),
    };
    let session = id.as_str();
    let after = match request.param("after").map(str::parse::<i64>) {
        None => 0,
        Some(Ok(after)) => after,
        Some(Err(_)) => return failure(400, "after must be a number"),
    };
    let wait_s = match request.param("wait").map(str::parse::<u64>) {
        None => 0,
        Some(Ok(wait_s)) => wait_s.min(feed::MAX_WAIT_S),
        Some(Err(_)) => return failure(400, "wait must be a number of seconds"),
    };
    // Past the limit of waiting requests, the request is answered at once.
    let waiter = if wait_s > 0 { Waiter::take() } else { None };
    let wait = Duration::from_secs(if waiter.is_some() { wait_s } else { 0 });
    let deadline = Instant::now() + wait;
    loop {
        // Read the count of writes before the database, so a write between the two still wakes
        // the request.
        let seen = feed::writes();
        let lines = match transcripts::after(conn, session, after) {
            Ok(lines) => lines,
            Err(error) => return failure(500, &error.to_string()),
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if !lines.is_empty() || left.is_zero() {
            return Response::json(200, &json!(TranscriptPage { session: id, lines }));
        }
        feed::wait_for_write(seen, left.min(feed::RECHECK));
    }
}

/// The session a request names. A session ID that has stored lines names itself. Otherwise a
/// ticket ID names the last session with lines on that ticket (so `ignite pool watch` can follow
/// a cloud session or another machine's worker by ticket), and a ticket with none is 404.
fn resolve(
    conn: &Connection,
    target: &str,
) -> ignite_store::Result<Result<ignite_core::ids::SessionId, Response>> {
    use ignite_core::ids::{SessionId, TicketId};
    let session = SessionId::new(target).ok();
    if let Some(id) = &session
        && !transcripts::tail(conn, id.as_str(), 1)?.is_empty()
    {
        return Ok(Ok(id.clone()));
    }
    // A CLI session ID with no lines yet still names itself, so a reader may wait for its first
    // line. Any other target that no session has lines for is a ticket.
    if let Some(id) = session.as_ref().filter(|id| id.is_cli()) {
        return Ok(Ok(id.clone()));
    }
    if TicketId::new(target).is_ok() {
        return Ok(match transcripts::sessions_of(conn, target)?.pop() {
            Some(last) => Ok(last),
            None => Err(failure(404, "no session has lines on this ticket")),
        });
    }
    Ok(session.ok_or_else(|| failure(400, "invalid session")))
}

fn failure(status: u16, message: &str) -> Response {
    Response::json(status, &json!({ "error": message }))
}
