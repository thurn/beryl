//! The work token's routes (see [`super`]): reading its ticket and the ticket's ancestors with
//! their attachments, commenting on its own ticket, sending the ticket's saved work as a git
//! bundle, which the hub's machine pushes to the ticket's saved-work ref, and claiming, landing
//! and releasing the ticket (see `dispatch_cloud_work.rs`).
//!
//! A ticket that is neither the token's own nor one of its ancestors answers 404, as an unknown
//! ticket does, so a token learns nothing about other tickets.

use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::Connection;
use serde_json::json;

use ignite_core::ids::{SessionId, TicketId};
use ignite_core::protocol::cloud::{BundleStored, CloudClaim, CloudComment, CloudRelease};
use ignite_core::protocol::hub::Landed;
use ignite_core::protocol::tickets::{BatchRequest, Operation};
use ignite_core::time::Timestamp;
use ignite_core::traits::Error as GitError;
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::hub::cloud_tokens::{self, Grant};
use ignite_store::hub::{attachments, tickets};

use super::{BundleTarget, CloudFiles, MAX_BUNDLE_BYTES, cloud_writer, failure, redact_text};
use crate::attachments::AttachmentFiles;
use crate::routes::Response;
use crate::routes::attachments::file_response;
use crate::routes::dispatch::{CloudWorker, claim_for_cloud, land_for_cloud, release_for_cloud};

/// The longest comment a cloud session may post, in bytes.
const MAX_COMMENT_BYTES: usize = 64 * 1024;

/// The most comments one session may write on its ticket, and their most bytes in total.
const MAX_SESSION_COMMENTS: u64 = 200;
const MAX_SESSION_COMMENT_BYTES: u64 = 1024 * 1024;

/// Gives each bundle being pushed in this process a distinct file name.
static NEXT_BUNDLE: AtomicU64 = AtomicU64::new(0);

/// The token's ticket and its ancestors, nearest first.
fn chain(grant: &Grant) -> Vec<TicketId> {
    std::iter::successors(Some(grant.ticket.clone()), TicketId::parent).collect()
}

fn not_found() -> Response {
    failure(404, "no such ticket")
}

/// `GET /cloud/v1/tickets/<id>`: the token's ticket or one of its ancestors, with its comments
/// and attachments, and its history with `?history=1`.
pub(super) fn ticket(
    conn: &Connection,
    grant: &Grant,
    id: &str,
    query: &[(String, String)],
    now: Timestamp,
) -> Response {
    let resolved = match tickets::resolve(conn, id) {
        Ok(Some(resolved)) => resolved,
        Ok(None) => return not_found(),
        Err(error) => return failure(500, &error.to_string()),
    };
    if !chain(grant).contains(&resolved) {
        return not_found();
    }
    let history = query
        .iter()
        .any(|(key, value)| key == "history" && matches!(value.as_str(), "1" | "true"));
    let detail = match tickets::get(conn, resolved.as_str(), true, history, now) {
        Ok(Some(detail)) => detail,
        Ok(None) => return not_found(),
        Err(error) => return failure(500, &error.to_string()),
    };
    let mut value = json!(detail);
    match attachments::list(conn, resolved.as_str()) {
        Ok(attached) if !attached.is_empty() => value["attachments"] = json!(attached),
        Ok(_) => {}
        Err(error) => return failure(500, &error.to_string()),
    }
    Response::json(200, &value)
}

/// `GET /cloud/v1/attachments`: the attachments of the token's ticket and its ancestors,
/// nearest ticket first.
pub(super) fn attachments(conn: &Connection, grant: &Grant) -> Response {
    let mut found = Vec::new();
    for id in chain(grant) {
        match attachments::list(conn, id.as_str()) {
            Ok(list) => found.extend(list),
            Err(error) => return failure(500, &error.to_string()),
        }
    }
    Response::json(200, &json!(found))
}

/// `GET /cloud/v1/attachments/<name>`: the file of the nearest ticket in the chain that has an
/// attachment of that name.
pub(super) fn attachment(
    conn: &Connection,
    grant: &Grant,
    name: &str,
    files: &AttachmentFiles,
) -> Response {
    for id in chain(grant) {
        match attachments::get(conn, id.as_str(), name) {
            Ok(Some(found)) if found.removed_at.is_some() => {
                return failure(410, "the file was removed");
            }
            Ok(Some(found)) => return file_response(files, &found.sha256, &found.media_type),
            Ok(None) => {}
            Err(error) => return failure(500, &error.to_string()),
        }
    }
    failure(404, "no such attachment")
}

/// `POST /cloud/v1/comments`: a [`CloudComment`] on the token's own ticket, and nothing else.
/// The body names no ticket, so it cannot reach another one, and it becomes one comment
/// operation, never a general batch.
pub(super) fn comment(
    conn: &mut Connection,
    grant: &Grant,
    body: &[u8],
    now: Timestamp,
) -> Response {
    let Ok(comment) = serde_json::from_slice::<CloudComment>(body) else {
        return failure(400, "the body must be a comment");
    };
    let text = comment.text.trim();
    if text.is_empty() || text.len() > MAX_COMMENT_BYTES {
        return failure(400, "a comment holds 1 to 65536 bytes");
    }
    let text = redact_text(text);
    match cloud_tokens::session_comments(conn, &grant.ticket, &grant.session) {
        Ok((count, bytes))
            if count < MAX_SESSION_COMMENTS
                && bytes + text.len() as u64 <= MAX_SESSION_COMMENT_BYTES => {}
        Ok(_) => return failure(507, "the session has written all the comments it may"),
        Err(error) => return failure(500, &error.to_string()),
    }
    let writer = cloud_writer(grant);
    let request = BatchRequest {
        preconditions: Vec::new(),
        ops: vec![Operation::Comment {
            id: grant.ticket.as_str().to_owned(),
            text,
        }],
    };
    match batch::apply(conn, &request, &writer.actor, writer.machine.as_str(), now) {
        Ok(BatchOutcome::Applied(_)) => {}
        Ok(BatchOutcome::Conflict(_)) => return failure(409, "the comment was not stored"),
        Err(error) => return failure(500, &error.to_string()),
    }
    let stored = tickets::get(conn, grant.ticket.as_str(), true, false, now)
        .ok()
        .flatten()
        .and_then(|detail| detail.comments)
        .and_then(|comments| comments.into_iter().last());
    match stored {
        Some(stored) => Response::json(200, &json!(stored)),
        None => failure(500, "the stored comment was not found"),
    }
}

/// `PUT /cloud/v1/bundle`: the ticket's saved work as a git bundle, which the hub's machine
/// pushes to the ticket's saved-work ref, since a container may push no ref but a branch. Every
/// bundle counts against [`MAX_BUNDLE_BYTES`], even one git refuses, since its objects may
/// already be in the hub's checkout.
pub(super) fn bundle(
    conn: &Connection,
    grant: &Grant,
    body: &[u8],
    files: &CloudFiles<'_>,
    now: Timestamp,
) -> Response {
    let Some(target) = files.target else {
        return failure(503, "this hub has no checkout to push bundles from");
    };
    if body.is_empty() {
        return failure(400, "the body must be a git bundle");
    }
    match cloud_tokens::add_bundle_bytes(conn, &grant.hash, body.len() as u64, MAX_BUNDLE_BYTES) {
        Ok(true) => {}
        Ok(false) => return failure(507, "the session has sent all the saved work it may"),
        Err(error) => return failure(500, &error.to_string()),
    }
    if let Err(error) = std::fs::create_dir_all(files.bundles) {
        return failure(500, &error.to_string());
    }
    let file = files.bundles.join(format!(
        "{}-{}-{}.bundle",
        grant.ticket,
        std::process::id(),
        NEXT_BUNDLE.fetch_add(1, Ordering::Relaxed)
    ));
    if let Err(error) = std::fs::write(&file, body) {
        return failure(500, &error.to_string());
    }
    let saved = saved_ref(target, grant);
    let pushed = ignite_git::bundle::push(&target.repo, &file, &target.remote, &saved);
    let _ = std::fs::remove_file(&file);
    match pushed {
        Ok(_) => {
            if let Err(error) = cloud_tokens::mark_bundle_pushed(conn, &grant.hash, now) {
                return failure(500, &error.to_string());
            }
            Response::json(
                200,
                &json!(BundleStored {
                    saved,
                    bytes: body.len() as u64,
                }),
            )
        }
        Err(GitError::Invalid(message)) => failure(422, &message),
        Err(GitError::Unreachable(message)) => failure(502, &message),
        Err(error) => failure(500, &error.to_string()),
    }
}

/// The saved-work ref the hub pushes the token's bundles to, such as `refs/ignite/tickets/T1`.
fn saved_ref(target: &BundleTarget, grant: &Grant) -> String {
    format!("{}{}", target.saved_prefix, grant.ticket)
}

/// The machine and session the token works as, and its ticket.
fn worker(grant: &Grant) -> CloudWorker {
    let writer = cloud_writer(grant);
    CloudWorker {
        ticket: grant.ticket.clone(),
        machine: writer.machine,
        session: SessionId::new(grant.session.as_str())
            .expect("a cloud session ID makes a valid session ID"),
    }
}

/// `POST /cloud/v1/claim`: claims the token's ticket from the cloud's reservation, in the tree
/// the [`CloudClaim`] names, and answers its brief.
pub(super) fn claim(conn: &mut Connection, grant: &Grant, body: &[u8], now: Timestamp) -> Response {
    let Ok(claim) = serde_json::from_slice::<CloudClaim>(body) else {
        return failure(400, "the body must name a tree");
    };
    claim_for_cloud(conn, &worker(grant), claim.tree, now)
}

/// `POST /cloud/v1/landed`: records the landing of the token's ticket.
pub(super) fn landed(
    conn: &mut Connection,
    grant: &Grant,
    body: &[u8],
    files: &CloudFiles<'_>,
    now: Timestamp,
) -> Response {
    let landed = match serde_json::from_slice::<Landed>(body) {
        Ok(landed) => landed,
        Err(error) => return failure(400, &format!("invalid landing: {error}")),
    };
    land_for_cloud(conn, &worker(grant), landed, now, files.test_paths)
}

/// `POST /cloud/v1/release`: gives the token's ticket back as its worker's release, with the
/// saved-work ref as its branch when a bundle was pushed with this token.
pub(super) fn release(
    conn: &mut Connection,
    grant: &Grant,
    body: &[u8],
    files: &CloudFiles<'_>,
    now: Timestamp,
) -> Response {
    let Ok(release) = serde_json::from_slice::<CloudRelease>(body) else {
        return failure(400, "the body must be a release");
    };
    let saved = match (files.target, cloud_tokens::bundle_pushed(conn, &grant.hash)) {
        (_, Err(error)) => return failure(500, &error.to_string()),
        (Some(target), Ok(true)) => Some(saved_ref(target, grant)),
        _ => None,
    };
    release_for_cloud(
        conn,
        &worker(grant),
        release.reason,
        release.needs,
        saved,
        now,
    )
}
