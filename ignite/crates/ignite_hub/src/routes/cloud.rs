//! Cloud workers' routes: everything the hub's cloud listener serves, and the private routes the
//! launcher daemon calls (see [`ignite_core::protocol::cloud`]).
//!
//! The cloud listener is reachable from the internet, so it answers only the (method, path)
//! pairs in [`CLOUD_ROUTES`] and 404 to every other request, before it opens a database
//! connection or reads a body. These routes never go through the private listener's `writer`
//! or `auth::authorize`, so a machine token or an `X-Actor` header means nothing here. Each
//! route that takes a token checks it ([`authorize`]) before the server reads the body, and
//! answers 401 with no detail to a token that is missing, unknown, expired, revoked or of the
//! wrong scope. A route that writes builds its own [`Writer`] from the token
//! ([`cloud_writer`]): machine `cloud-<session>`, actor the session.
//!
//! - [`cloud_work`] serves the work token's routes: reading any ticket and its attachments,
//!   commenting on any ticket, telling any ticket's holder and filing tickets, as a fleet worker
//!   does, and its own ticket's saved work as a bundle, claim, landing, release and close. It also
//!   reads the result cache and the check history through the private routes' own handlers in
//!   `routes::checks`, but writes neither.
//! - [`cloud_delegation`] serves the delegated commands' routes: the work token's requests and
//!   reads of results, and on the private listener the fleet machines that run them.
//! - [`cloud_report`] serves the report token's routes: the digest, the usage and the one
//!   transcript, each redacted of anything shaped like a code or token ([`redact`]).
//!
//! The server enforces the limits around these routes (its request-thread cap, the read timeout,
//! the body limits and a request rate per token); the storage caps per token or session are
//! checked here: one transcript, [`MAX_DIGEST_BYTES`] of digest, [`MAX_BUNDLE_BYTES`] of bundles,
//! and caps on the comments and the usage a session stores.

#[path = "cloud_delegation.rs"]
pub mod cloud_delegation;
#[path = "cloud_report.rs"]
mod cloud_report;
#[path = "cloud_work.rs"]
mod cloud_work;

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::json;

use ignite_core::ids::MachineId;
use ignite_core::protocol::cloud::{
    CLOUD_PREFIX, CloudProvider, CloudRoute, CloudRouteKind, CloudSessionRegister,
    CloudSessionRegistered, ExchangeReply, ExchangeRequest, SESSIONS_ROUTE, cloud_route,
};
use ignite_core::time::Timestamp;
use ignite_store::hub::cloud_launches;
use ignite_store::hub::cloud_tokens::{self, CODE_PREFIX, Grant, REPORT_PREFIX, WORK_PREFIX};

use super::dispatch::CLOUD_MACHINE;
use super::{Request, Response, checks};
use crate::attachments::AttachmentFiles;
use crate::auth::Writer;

pub use cloud_report::store_transcript;

/// The largest body the cloud listener reads, except the transcript's and the exchange's.
pub const MAX_CLOUD_BODY: u64 = 8 * 1024 * 1024;

/// The largest body of an exchange, which anyone may send since it takes no token. It holds
/// only a code.
pub const MAX_EXCHANGE_BODY: u64 = 4 * 1024;

/// The largest transcript one report token may send.
pub const MAX_TRANSCRIPT_BYTES: u64 = 64 * 1024 * 1024;

/// The most digest text one report token may store.
pub const MAX_DIGEST_BYTES: u64 = 32 * 1024 * 1024;

/// The most saved work one work token may send as bundles, in total.
pub const MAX_BUNDLE_BYTES: u64 = 512 * 1024 * 1024;

/// Where a git bundle of a cloud session's saved work goes: the hub's machine's checkout, its
/// remote and the prefix of the saved-work refs, such as `refs/ignite/tickets/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleTarget {
    pub repo: PathBuf,
    pub remote: String,
    pub saved_prefix: String,
    pub staging: String,
    pub master: String,
}

/// What the cloud routes need beyond the database.
pub struct CloudFiles<'a> {
    /// The ticket attachments' files.
    pub attachments: &'a AttachmentFiles,
    /// The directory the cloud sessions' transcripts are stored in, one file per session.
    pub transcripts: &'a Path,
    /// The directory a bundle is written to while it is pushed.
    pub bundles: &'a Path,
    /// `None` on a hub with no checkout, which answers 503 to a bundle.
    pub target: Option<&'a BundleTarget>,
    /// The repository's test paths, which a landing's fix outcome is classified by.
    pub test_paths: &'a [String],
}

/// One request to a cloud route, its token checked and its body read.
pub struct CloudCall<'a> {
    pub route: &'static CloudRoute,
    /// The path after [`CLOUD_PREFIX`], such as `/tickets/T1.2`.
    pub path: &'a str,
    pub query: &'a [(String, String)],
    /// The token's grant; `None` only for the exchange, which takes no token.
    pub grant: Option<&'a Grant>,
    pub body: &'a [u8],
}

/// The cloud route `method` and the decoded request path `path` name, or `None` for anything
/// the cloud listener does not serve.
pub fn route_of(method: &str, path: &str) -> Option<&'static CloudRoute> {
    cloud_route(method, path)
}

/// The cloud listener's answer to anything outside [`CLOUD_ROUTES`].
///
/// [`CLOUD_ROUTES`]: ignite_core::protocol::cloud::CLOUD_ROUTES
pub fn unknown() -> Response {
    // Not cached, so a cache never keeps the refusal of a route added later.
    Response::json(404, &json!({ "error": "Unknown route" }))
        .with_header("Cache-Control", "no-store".to_owned())
}

/// The answer to a refused token, which says nothing about why.
pub fn refused() -> Response {
    Response::json(401, &json!({}))
}

/// The grant of the bearer token in `authorization` for `route`: `Ok(None)` for the exchange,
/// which takes none, and [`refused`] for a token that is missing, unknown, expired, revoked or
/// of another scope than the route's.
pub fn authorize(
    conn: &Connection,
    route: &CloudRoute,
    authorization: Option<&str>,
    now: Timestamp,
) -> Result<Option<Grant>, Response> {
    let Some(scope) = route.scope else {
        return Ok(None);
    };
    let token = authorization
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim())
        .ok_or_else(refused)?;
    match cloud_tokens::verify(conn, token, now) {
        Ok(Some(grant)) if grant.scope == scope => Ok(Some(grant)),
        Ok(_) => Err(refused()),
        Err(error) if error.is_busy() => Err(Response::busy(&error)),
        Err(error) => Err(failure(500, &error.to_string())),
    }
}

/// The writer of a cloud route's change: the session's ephemeral machine, `cloud-<session>`,
/// and the session as the actor.
pub fn cloud_writer(grant: &Grant) -> Writer {
    let session = grant.session.as_str();
    Writer {
        machine: MachineId::new(machine_name(session))
            .expect("a cloud session ID makes a valid machine ID"),
        actor: session.to_owned(),
    }
}

fn machine_name(session: &str) -> String {
    format!("cloud-{session}")
}

/// Answers a cloud route other than the transcript, whose body the server streams to
/// [`store_transcript`] instead.
pub fn handle(
    conn: &mut Connection,
    call: &CloudCall<'_>,
    files: &CloudFiles<'_>,
    now: Timestamp,
) -> Response {
    let Some(grant) = call.grant else {
        return exchange(conn, call.body, now);
    };
    match call.route.kind {
        CloudRouteKind::Comment => cloud_work::comment(conn, grant, call.body, now),
        CloudRouteKind::CreateTicket => cloud_work::create(conn, grant, call.body, now),
        CloudRouteKind::Tell => cloud_work::tell(conn, grant, call.body, now),
        CloudRouteKind::Attachments => cloud_work::attachments(conn, grant, call.query),
        CloudRouteKind::Bundle => cloud_work::bundle(conn, grant, call.body, files, now),
        CloudRouteKind::Claim => cloud_work::claim(conn, grant, call.body, now),
        CloudRouteKind::Landed => cloud_work::landed(conn, grant, call.body, files, now),
        CloudRouteKind::Release => cloud_work::release(conn, grant, call.body, files, now),
        CloudRouteKind::Close => cloud_work::close(conn, grant, call.body, now),
        CloudRouteKind::Digest => cloud_report::digest(conn, grant, call.body, now),
        CloudRouteKind::Usage => cloud_report::usage(conn, grant, call.body, now),
        CloudRouteKind::Records => cloud_work::records(conn, grant, call.body),
        CloudRouteKind::Progress => cloud_work::progress(conn, grant, call.body, now),
        CloudRouteKind::GateFailure => cloud_report::gate_failure(conn, grant, call.body, now),
        CloudRouteKind::BaselineFailure => {
            cloud_report::baseline_failure(conn, grant, call.body, files.target, now)
        }
        CloudRouteKind::Emergency => super::emergency_now::reply(conn, now),
        CloudRouteKind::LookupResults => {
            let Ok(request) = serde_json::from_slice(call.body) else {
                return failure(400, "the body must be a lookup request");
            };
            checks::lookup(conn, &request, now).unwrap_or_else(|response| response)
        }
        CloudRouteKind::CheckStats => {
            super::check_page::stats(conn, call.query).unwrap_or_else(|response| response)
        }
        CloudRouteKind::CheckFixOutcomes => {
            checks::fixes(conn, call.query, now).unwrap_or_else(|response| response)
        }
        CloudRouteKind::Ticket => {
            let id = call.path.trim_start_matches("/tickets/");
            cloud_work::ticket(conn, id, call.query, now)
        }
        CloudRouteKind::Attachment => {
            let name = call.path.trim_start_matches("/attachments/");
            cloud_work::attachment(conn, grant, name, call.query, files.attachments)
        }
        CloudRouteKind::Exchange
        | CloudRouteKind::Transcript
        | CloudRouteKind::SubmitDelegation
        | CloudRouteKind::ReadDelegation => unknown(),
    }
}

/// `POST /cloud/v1/exchange`: trades a code for the session's tokens, once.
fn exchange(conn: &mut Connection, body: &[u8], now: Timestamp) -> Response {
    let Ok(request) = serde_json::from_slice::<ExchangeRequest>(body) else {
        return failure(400, "the body must be an exchange request");
    };
    match cloud_tokens::exchange(conn, request.code.trim(), now) {
        Ok(Some(tokens)) => Response::json(
            200,
            &json!(ExchangeReply {
                machine: machine_name(tokens.session.as_str()),
                session: tokens.session,
                ticket: tokens.ticket,
                work_token: tokens.work_token,
                work_expires_at: tokens.work_expires_at,
                report_token: tokens.report_token,
                report_expires_at: tokens.report_expires_at,
            }),
        )
        .with_header("Cache-Control", "no-store".to_owned()),
        Ok(None) => refused(),
        Err(error) => failure(500, &error.to_string()),
    }
}

/// `text` with every string shaped like a cloud code or token replaced by its prefix and
/// `[redacted]`. A secret is its prefix followed by lowercase hexadecimal digits, so this finds
/// one in any text, JSON included, without knowing the secret.
pub fn redact(text: &[u8]) -> Vec<u8> {
    const MARK: &[u8] = b"[redacted]";
    let prefixes = [CODE_PREFIX, WORK_PREFIX, REPORT_PREFIX].map(str::as_bytes);
    let mut out = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        let found = prefixes
            .iter()
            .find(|prefix| text[index..].starts_with(prefix));
        let Some(prefix) = found else {
            out.push(text[index]);
            index += 1;
            continue;
        };
        let start = index + prefix.len();
        let end = start
            + text[start..]
                .iter()
                .take_while(|byte| byte.is_ascii_hexdigit())
                .count();
        out.extend_from_slice(prefix);
        if end > start {
            out.extend_from_slice(MARK);
        }
        index = end;
    }
    out
}

/// [`redact`] for text, which stays valid UTF-8 since only ASCII is replaced.
pub fn redact_text(text: &str) -> String {
    String::from_utf8(redact(text.as_bytes())).unwrap_or_else(|_| String::new())
}

/// The cloud's routes on the private listener: the launcher's, which are registering a session
/// it started (`POST /cloud/sessions`) here and the routes in `dispatch::cloud_launch` (the code
/// of a reservation, giving a ticket back, and each tier's routine), and the operator's manual
/// launch in `dispatch::cloud_manual`. `None` for any other path.
pub fn handle_private(
    conn: &mut Connection,
    request: &Request,
    now: Timestamp,
) -> Option<Response> {
    handle_private_with_staging(conn, request, None, now)
}

/// Like [`handle_private`], also checking `staging` for already-landed commits before releasing
/// a claimed ticket.
pub fn handle_private_with_staging(
    conn: &mut Connection,
    request: &Request,
    staging: Option<&crate::staging_landings::StagingRepo>,
    now: Timestamp,
) -> Option<Response> {
    if request.path == SESSIONS_ROUTE {
        return Some(if request.method == "POST" {
            register(conn, request, now)
        } else {
            failure(405, "use POST for /cloud/sessions")
        });
    }
    super::dispatch::cloud_manual::handle(conn, request, now)
        .or_else(|| super::dispatch::cloud_launch::handle_with_staging(conn, request, staging, now))
}

/// `POST /cloud/sessions`: binds the session the launcher started to the ticket's live code, so
/// the exchange names it, and claims the ticket for the session's machine (`cloud-<session>`),
/// so it is in progress from the launch. Not accepted when the ticket has no code left to trade
/// or the cloud's reservation of it has ended.
///
/// While the cloud holds a reservation of the ticket, the session must be of the reservation's
/// provider (409 otherwise), as its ID's shape says. A Codex thread must also be the one its
/// launch named, which the code was bound to when it was minted, and the reply names that
/// original thread.
fn register(conn: &mut Connection, request: &Request, now: Timestamp) -> Response {
    if request.writer.is_none() {
        return failure(401, "Missing or unknown token");
    }
    let body: CloudSessionRegister = match serde_json::from_slice(&request.body) {
        Ok(body) => body,
        Err(error) => return failure(400, &format!("invalid session: {error}")),
    };
    if let Err(refusal) = registrable(conn, &body, now) {
        return refusal;
    }
    let registered = cloud_tokens::register_session(conn, &body.ticket, &body.session, now)
        .map_err(|error| failure(500, &error.to_string()))
        .and_then(|accepted| {
            if !accepted {
                return Ok(false);
            }
            // The ticket is in progress from here, not from the session's `ignite start`.
            super::dispatch::cloud_work::claim_at_launch(conn, &body.ticket, &body.session, now)
        });
    match registered {
        Ok(accepted) => Response::json(
            200,
            &json!(CloudSessionRegistered {
                session: body.session,
                accepted,
            }),
        ),
        Err(refusal) => refusal,
    }
}

/// Refuses the registration of a session whose provider is not the reservation's, or of a Codex
/// thread other than the one the ticket's code was bound to.
fn registrable(
    conn: &Connection,
    body: &CloudSessionRegister,
    now: Timestamp,
) -> Result<(), Response> {
    let reserved = cloud_launches::provider_of(conn, &body.ticket, CLOUD_MACHINE, None, now)
        .map_err(|error| failure(500, &error.to_string()))?;
    let Some(reserved) = reserved else {
        // No reservation: the code has lapsed with it, so the session is not accepted.
        return Ok(());
    };
    let provider = CloudProvider::of(&body.session);
    if reserved != Some(provider) {
        let reserved = reserved.map_or("an unknown provider", CloudProvider::as_str);
        return Err(failure(
            409,
            &format!(
                "{} is reserved for {reserved}, and {} is a {} session",
                body.ticket,
                body.session,
                provider.as_str()
            ),
        ));
    }
    if provider == CloudProvider::Codex {
        let bound = cloud_tokens::code_session(conn, &body.ticket, now)
            .map_err(|error| failure(500, &error.to_string()))?;
        if let Some(bound) = bound
            && bound.as_deref() != Some(body.session.as_str())
        {
            return Err(failure(
                409,
                &format!(
                    "{}'s code is bound to the thread its launch named, not {}",
                    body.ticket, body.session
                ),
            ));
        }
    }
    Ok(())
}

/// The path after [`CLOUD_PREFIX`].
pub fn rest_of(path: &str) -> &str {
    path.strip_prefix(CLOUD_PREFIX).unwrap_or(path)
}

fn failure(status: u16, message: &str) -> Response {
    Response::json(status, &json!({ "error": message }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_tokens_are_redacted_wherever_they_appear() {
        let token = format!("{WORK_PREFIX}{}", "ab12".repeat(16));
        let code = format!("{CODE_PREFIX}{}", "0f".repeat(16));
        let text = format!(
            "{{\"cmd\":\"curl -H 'Authorization: Bearer {token}'\",\"code\":\"{code}\"}} \
             {REPORT_PREFIX}9f and igcx_00 and a commit 0123456789abcdef"
        );
        let redacted = redact_text(&text);
        assert!(
            !redacted.contains(&token[WORK_PREFIX.len()..]),
            "{redacted}"
        );
        assert!(!redacted.contains("0f0f"), "{redacted}");
        assert!(redacted.contains(&format!("Bearer {WORK_PREFIX}[redacted]'")));
        assert!(redacted.contains(&format!("{REPORT_PREFIX}[redacted] and igcx_00")));
        assert!(redacted.ends_with("a commit 0123456789abcdef"));
    }
}
