//! Reports from cloud workers (see [`super`]). The work token can ask the hub to corroborate
//! a failed staging check. The report token's routes store the same records as a fleet worker's,
//! after redacting anything shaped like a code or token.
//!
//! - `POST /cloud/v1/digest`: digest lines, in `transcript_lines` as a CLI worker's daemon sends
//!   them (`routes::transcripts`), under the machine `cloud-<session>`, so the session page shows
//!   them. Each line must name the token's session; up to [`MAX_DIGEST_BYTES`] per token.
//! - `POST /cloud/v1/usage`: each model request's tokens, once per request, in `cloud_usage`,
//!   up to [`MAX_SESSION_USAGE_ROWS`] per session.
//! - `POST /cloud/v1/gate-failure`: why a gate process exited before writing a verdict, in a
//!   comment on the session's ticket.
//! - `PUT /cloud/v1/transcript`: the session's whole transcript, once per token, streamed to
//!   `<session>.jsonl` in the hub's cloud transcript directory, up to [`MAX_TRANSCRIPT_BYTES`].

use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};

use rusqlite::{Connection, TransactionBehavior, params};
use serde_json::json;

use ignite_core::ids::SessionId;
use ignite_core::protocol::cli::TranscriptAppendReply;
use ignite_core::protocol::cli::TranscriptSession;
use ignite_core::protocol::cloud::{
    CloudDigest, CloudGateFailure, CloudUsage, TranscriptStored, UsageStored,
};
use ignite_core::protocol::hub::BaselineFailure;
use ignite_core::protocol::tickets::{BatchRequest, Operation};
use ignite_core::time::Timestamp;
use ignite_store::hub::cloud_tokens::{self, Grant};
use ignite_store::hub::{batch, transcripts};

use super::{
    BundleTarget, CloudFiles, MAX_DIGEST_BYTES, MAX_TRANSCRIPT_BYTES, cloud_writer, failure,
    redact, redact_text,
};
use crate::routes::Response;

/// The most requests one usage post may hold.
const MAX_USAGE_REQUESTS: usize = 10_000;

/// The most requests' usage one session may store.
const MAX_SESSION_USAGE_ROWS: u64 = 100_000;

/// The longest name the report routes store: a request's id or a model's.
const MAX_NAME_BYTES: usize = 256;

/// A report token may write at most this many gate failure comments.
const MAX_GATE_REPORTS: i64 = 200;

/// A work token can request fleet verification only while its session holds its ticket.
pub(super) fn baseline_failure(
    conn: &mut Connection,
    grant: &Grant,
    body: &[u8],
    target: Option<&BundleTarget>,
    now: Timestamp,
) -> Response {
    let Ok(report) = serde_json::from_slice::<BaselineFailure>(body) else {
        return failure(
            400,
            "the body must name a staging baseline and the result keys",
        );
    };
    let Some(target) = target else {
        return failure(503, "the hub has no checkout to confirm staging");
    };
    let writer = cloud_writer(grant);
    let held = conn.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM tickets WHERE id = ?1 AND status = 'in_progress'
             AND session = ?2 AND machine = ?3 AND tree IS NOT NULL
         )",
        params![
            grant.ticket.as_str(),
            grant.session.as_str(),
            writer.machine.as_str()
        ],
        |row| row.get::<_, bool>(0),
    );
    match held.map_err(ignite_store::StoreError::from) {
        Ok(true) => {}
        Ok(false) => return failure(409, "the session has no active build tree for its ticket"),
        Err(error) if error.is_busy() => return Response::busy(&error),
        Err(error) => return failure(500, &error.to_string()),
    }
    match super::checks::baseline::resolve(conn, target, &report, now) {
        Ok(answer) => Response::json(200, &json!(answer)),
        Err(error) if error.is_busy() => Response::busy(&error),
        Err(ignite_store::StoreError::Rejected(reason)) => failure(409, &reason),
        Err(error) => failure(500, &error.to_string()),
    }
}

/// `POST /cloud/v1/gate-failure`: records the daemon's evidence on the token's own ticket,
/// including after the ticket is released. A repeated report for the same handle is harmless.
pub(super) fn gate_failure(
    conn: &mut Connection,
    grant: &Grant,
    body: &[u8],
    now: Timestamp,
) -> Response {
    let Ok(report) = serde_json::from_slice::<CloudGateFailure>(body) else {
        return failure(400, "the body must be a gate failure");
    };
    if !report.is_valid() {
        return failure(
            400,
            "a gate failure names check or land and has bounded evidence",
        );
    }
    match store_gate_failure(conn, grant, &report, now) {
        Ok(true) => Response::json(200, &json!({})),
        Ok(false) => failure(507, "the session has reported all the gate failures it may"),
        Err(error) if error.is_busy() => Response::busy(&error),
        Err(error) => failure(500, &error.to_string()),
    }
}

fn store_gate_failure(
    conn: &mut Connection,
    grant: &Grant,
    report: &CloudGateFailure,
    now: Timestamp,
) -> ignite_store::Result<bool> {
    let writer = cloud_writer(grant);
    let mut tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let prefix = format!("Cloud gate {} (", report.handle);
    let (total, already_recorded): (i64, bool) = tx.query_row(
        "SELECT count(*), coalesce(max(instr(text, ?3) = 1), 0)
         FROM comments WHERE ticket = ?1 AND author = ?2 AND instr(text, 'Cloud gate ') = 1",
        params![grant.ticket.as_str(), writer.actor, prefix],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if already_recorded {
        return Ok(true);
    }
    if total >= MAX_GATE_REPORTS {
        return Ok(false);
    }
    let text = redact_text(&format!(
        "{prefix}ignite {}) {} before writing a verdict ({}).\nLast stage: {}\n{}",
        report.verb,
        report.verdict(),
        report.exit,
        report.stage,
        report.error,
    ));
    let request = BatchRequest {
        preconditions: Vec::new(),
        ops: vec![Operation::Comment {
            id: grant.ticket.to_string(),
            text: text.trim_end().to_owned(),
        }],
    };
    let outcome = batch::apply_in(
        &mut tx,
        &request,
        &writer.actor,
        writer.machine.as_str(),
        now,
    )?;
    if !matches!(outcome, batch::BatchOutcome::Applied(_)) {
        return Err(ignite_store::StoreError::Invalid(
            "gate failure comment conflicted".to_owned(),
        ));
    }
    tx.commit()?;
    Ok(true)
}

/// `POST /cloud/v1/digest`.
pub(super) fn digest(conn: &Connection, grant: &Grant, body: &[u8], now: Timestamp) -> Response {
    let Ok(mut digest) = serde_json::from_slice::<CloudDigest>(body) else {
        return failure(400, "the body must be a digest");
    };
    let session = grant.session.as_str();
    if digest
        .lines
        .iter()
        .any(|line| line.session.as_str() != session)
    {
        return failure(400, "every line must name the token's session");
    }
    let mut bytes = 0_u64;
    for line in &mut digest.lines {
        line.ticket = Some(grant.ticket.clone());
        line.text = super::redact_text(&line.text);
        bytes += line.text.len() as u64;
    }
    match cloud_tokens::add_digest_bytes(conn, &grant.hash, bytes, MAX_DIGEST_BYTES) {
        Ok(true) => {}
        Ok(false) => return failure(507, "the session's digest is full"),
        Err(error) => return failure(500, &error.to_string()),
    }
    if digest
        .model
        .as_ref()
        .is_some_and(|model| model.len() > MAX_NAME_BYTES)
    {
        return failure(400, "the model's name is too long");
    }
    let writer = cloud_writer(grant);
    let model = digest.model.map(|model| super::redact_text(&model));
    if let Some(model) = model.filter(|model| !model.trim().is_empty()) {
        let Ok(id) = SessionId::new(session) else {
            return failure(500, "the session is not a session ID");
        };
        let record = TranscriptSession {
            session: id,
            model: Some(model),
            effort: None,
        };
        if let Err(error) = transcripts::record_sessions(conn, &[record], now) {
            return failure(500, &error.to_string());
        }
    }
    match transcripts::append(conn, &writer.machine, &digest.lines, now) {
        Ok(stored) => Response::json(200, &json!(TranscriptAppendReply { stored })),
        Err(error) => failure(500, &error.to_string()),
    }
}

/// `POST /cloud/v1/usage`.
pub(super) fn usage(conn: &Connection, grant: &Grant, body: &[u8], now: Timestamp) -> Response {
    let Ok(mut usage) = serde_json::from_slice::<CloudUsage>(body) else {
        return failure(400, "the body must be usage");
    };
    if usage.requests.len() > MAX_USAGE_REQUESTS {
        return failure(400, "too many requests in one post");
    }
    let long = |name: &str| name.len() > MAX_NAME_BYTES;
    if usage
        .requests
        .iter()
        .any(|request| long(&request.request) || long(&request.model))
    {
        return failure(400, "a request's id or model is too long");
    }
    for request in &mut usage.requests {
        request.request = super::redact_text(&request.request);
        request.model = super::redact_text(&request.model);
    }
    match cloud_tokens::session_usage_rows(conn, &grant.session) {
        Ok(rows) if rows + usage.requests.len() as u64 <= MAX_SESSION_USAGE_ROWS => {}
        Ok(_) => return failure(507, "the session's usage is full"),
        Err(error) => return failure(500, &error.to_string()),
    }
    match cloud_tokens::record_usage(conn, grant, &usage.requests, now) {
        Ok(stored) => Response::json(200, &json!(UsageStored { stored })),
        Err(error) => failure(500, &error.to_string()),
    }
}

/// `PUT /cloud/v1/transcript`: reads the transcript from `body` a line at a time, redacts each
/// line and writes it to the session's file, so the hub never holds the whole transcript in
/// memory. Answers 409 when the token sent one before and 413 when it is over
/// [`MAX_TRANSCRIPT_BYTES`]; a transcript not stored may be sent again.
pub fn store_transcript(
    conn: &Connection,
    grant: &Grant,
    body: &mut dyn Read,
    files: &CloudFiles<'_>,
    now: Timestamp,
) -> Response {
    match cloud_tokens::take_transcript(conn, &grant.hash, now) {
        Ok(true) => {}
        Ok(false) => return failure(409, "the session's transcript was stored already"),
        Err(error) => return failure(500, &error.to_string()),
    }
    let file = files
        .transcripts
        .join(format!("{}.jsonl", grant.session.as_str()));
    let partial = file.with_extension("jsonl.part");
    let written = fs::create_dir_all(files.transcripts)
        .and_then(|()| File::create(&partial))
        .and_then(|out| copy_redacted(body, out));
    let response = match written {
        Ok(Some(bytes)) => match fs::rename(&partial, &file) {
            Ok(()) => return Response::json(200, &json!(TranscriptStored { bytes })),
            Err(error) => failure(500, &error.to_string()),
        },
        Ok(None) => failure(413, "the transcript is too large"),
        Err(error) => failure(400, &format!("could not read the transcript: {error}")),
    };
    let _ = fs::remove_file(&partial);
    let _ = cloud_tokens::give_back_transcript(conn, &grant.hash);
    response
}

/// Copies `body` to `out` a line at a time, redacted. `None` when `body` holds more than
/// [`MAX_TRANSCRIPT_BYTES`].
fn copy_redacted(body: &mut dyn Read, out: File) -> std::io::Result<Option<u64>> {
    let mut reader = BufReader::new(body.take(MAX_TRANSCRIPT_BYTES + 1));
    let mut out = BufWriter::new(out);
    let mut line = Vec::new();
    let mut read = 0_u64;
    let mut written = 0_u64;
    loop {
        line.clear();
        let count = reader.read_until(b'\n', &mut line)?;
        if count == 0 {
            break;
        }
        read += count as u64;
        if read > MAX_TRANSCRIPT_BYTES {
            return Ok(None);
        }
        let redacted = redact(&line);
        out.write_all(&redacted)?;
        written += redacted.len() as u64;
    }
    out.flush()?;
    Ok(Some(written))
}
