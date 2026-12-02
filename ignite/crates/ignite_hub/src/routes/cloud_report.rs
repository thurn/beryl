//! The report token's routes (see [`super`]). Each stores where the same record of a fleet
//! worker goes, after redacting anything shaped like a code or token:
//!
//! - `POST /cloud/v1/digest`: digest lines, in `transcript_lines` as a CLI worker's daemon sends
//!   them (`routes::transcripts`), under the machine `cloud-<session>`, so the session page shows
//!   them. Each line must name the token's session; up to [`MAX_DIGEST_BYTES`] per token.
//! - `POST /cloud/v1/usage`: each model request's tokens, once per request, in `cloud_usage`,
//!   up to [`MAX_SESSION_USAGE_ROWS`] per session.
//! - `PUT /cloud/v1/transcript`: the session's whole transcript, once per token, streamed to
//!   `<session>.jsonl` in the hub's cloud transcript directory, up to [`MAX_TRANSCRIPT_BYTES`].

use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};

use rusqlite::Connection;
use serde_json::json;

use ignite_core::ids::SessionId;
use ignite_core::protocol::cli::TranscriptAppendReply;
use ignite_core::protocol::cli::TranscriptSession;
use ignite_core::protocol::cloud::{CloudDigest, CloudUsage, TranscriptStored, UsageStored};
use ignite_core::time::Timestamp;
use ignite_store::hub::cloud_tokens::{self, Grant};
use ignite_store::hub::transcripts;

use super::{CloudFiles, MAX_DIGEST_BYTES, MAX_TRANSCRIPT_BYTES, cloud_writer, failure, redact};
use crate::routes::Response;

/// The most requests one usage post may hold.
const MAX_USAGE_REQUESTS: usize = 10_000;

/// The most requests' usage one session may store.
const MAX_SESSION_USAGE_ROWS: u64 = 100_000;

/// The longest name the report routes store: a request's id or a model's.
const MAX_NAME_BYTES: usize = 256;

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
