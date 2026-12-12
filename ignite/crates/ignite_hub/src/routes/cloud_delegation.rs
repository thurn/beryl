//! Delegated commands' routes (see [`ignite_core::protocol::delegation`]): on the cloud
//! listener a session asks for a command and reads its result with its work token, and on the
//! private listener a fleet machine takes a command and sends its result with its machine token.
//!
//! None of them opens a database connection, so a session's read that waits for a result holds
//! only a request thread.

use std::time::Duration;

use serde_json::json;

use ignite_core::protocol::delegation::{
    DELEGATIONS_ROUTE, DelegationAsk, DelegationQueued, DelegationRequest, MAX_RESULT_BYTES,
    MAX_WAIT_S, NEXT_ROUTE, decode,
};
use ignite_core::time::Timestamp;
use ignite_store::hub::cloud_tokens::Grant;

use super::{failure, unknown};
use crate::delegations::{Daemon, Delegations, NotTaken, Read, Refused};
use crate::routes::{Request, Response};

/// The largest request body of a delegated command: its name and arguments.
pub const MAX_REQUEST_BODY: u64 = 16 * 1024;

/// Whether `path`, after `/cloud/v1`, is a delegated command's route.
pub fn is_delegation(path: &str) -> bool {
    path == DELEGATIONS_ROUTE || path.starts_with("/delegations/")
}

/// The session that made a request, and the daemons that have reported to the hub lately.
pub struct Asker<'a> {
    pub grant: &'a Grant,
    pub daemons: &'a [Daemon],
}

/// `POST /cloud/v1/delegations` and `GET /cloud/v1/delegations/<id>?wait=<seconds>`.
pub fn cloud(
    delegations: &Delegations,
    asker: &Asker,
    method: &str,
    path: &str,
    query: &[(String, String)],
    body: &[u8],
    now: Timestamp,
) -> Response {
    match method {
        "POST" if path == DELEGATIONS_ROUTE => {
            let Ok(request) = serde_json::from_slice::<DelegationRequest>(body) else {
                return failure(400, "the body must be a delegation request");
            };
            let (grant, daemons) = (asker.grant, asker.daemons);
            match delegations.submit(&grant.ticket, &grant.session, &request, daemons, now) {
                Ok(id) => Response::json(200, &json!(DelegationQueued { id })),
                Err(Refused::Invalid(message)) => failure(400, &message),
                Err(Refused::Busy(message)) => failure(429, &message),
                Err(Refused::Unserved(message)) => failure(409, &message),
            }
        }
        "GET" => {
            let id = &path["/delegations/".len()..];
            let wait = query
                .iter()
                .find(|(key, _)| key == "wait")
                .and_then(|(_, value)| value.parse::<u32>().ok())
                .unwrap_or(0)
                .min(MAX_WAIT_S);
            let wait = Duration::from_secs(u64::from(wait));
            match delegations.read(id, &asker.grant.session, wait, now) {
                Read::Unknown => failure(404, "no delegated command of this session has this id"),
                Read::Pending(pending) => Response::json(202, &json!(pending)),
                Read::Done(body) => Response {
                    status: 200,
                    content_type: "application/octet-stream",
                    body,
                    headers: Vec::new(),
                },
            }
            .with_header("Cache-Control", "no-store".to_owned())
        }
        _ => unknown(),
    }
}

/// `POST /delegations/next` and `PUT /delegations/<id>` on the private listener, which need a
/// machine's token. `None` for any other path.
pub fn private(delegations: &Delegations, request: &Request, now: Timestamp) -> Option<Response> {
    if !is_delegation(&request.path) || request.path == DELEGATIONS_ROUTE {
        return None;
    }
    let Some(writer) = &request.writer else {
        return Some(failure(401, "Missing or unknown token"));
    };
    let machine = writer.machine.as_str();
    Some(match (request.method.as_str(), request.path.as_str()) {
        ("POST", NEXT_ROUTE) => match serde_json::from_slice::<DelegationAsk>(&request.body) {
            Ok(ask) => {
                delegations.note_ask(&ask.names, machine, now);
                Response::json(200, &json!(delegations.take(&ask.names, machine, now)))
            }
            Err(error) => failure(400, &format!("invalid ask: {error}")),
        },
        ("PUT", path) => {
            let id = &path["/delegations/".len()..];
            if request.body.len() as u64 > MAX_RESULT_BYTES {
                return Some(failure(413, "the result is too large"));
            }
            if let Err(error) = decode(&request.body) {
                return Some(failure(400, &error));
            }
            match delegations.finish(id, machine, request.body.clone(), now) {
                Ok(()) => Response::json(200, &json!({ "stored": true })),
                Err(NotTaken::Unknown) => failure(404, "this machine runs no command with this id"),
                Err(NotTaken::Full) => failure(507, "the hub holds too many results now"),
            }
        }
        _ => failure(405, "use POST /delegations/next or PUT /delegations/<id>"),
    })
}
