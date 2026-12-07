//! The `cloud_tokens` table: the one-time exchange codes the hub gives cloud sessions and the
//! tokens a session trades its code for, and the `cloud_usage` table of the token use those
//! sessions report.
//!
//! A cloud session's credentials can leak through places a fleet machine's token never reaches,
//! such as a claude.ai transcript, so each one is narrow and short-lived:
//!
//! - a code is minted when the hub reserves a ticket for the cloud ([`mint_code`]). The launcher
//!   names the session it started for it ([`register_session`]), and the session trades the code
//!   once, within [`CODE_SECONDS`] ([`exchange`]);
//! - the work token that trade gives reads the ticket and its ancestors, comments on the ticket
//!   and sends its saved work. It ends when the ticket closes, loses its assignee or passes to
//!   another one (a trigger on `tickets` does this whatever route made the change), when upkeep finds the ticket neither
//!   reserved nor assigned ([`revoke_unheld`]), and [`WORK_SECONDS`] after it was minted at the
//!   latest;
//! - the report token only reports, and lasts [`REPORT_AFTER_WORK_SECONDS`] longer than the work
//!   token, so the session's last digest and transcript still arrive after it lands.
//!
//! Each secret is random, 128 bits for a code and 256 bits for a token, and begins with a prefix
//! that names its kind ([`CODE_PREFIX`], [`WORK_PREFIX`], [`REPORT_PREFIX`]), so the hub can find
//! and redact one in a digest or transcript. Only its SHA-256 is stored.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use ignite_core::ids::{CloudSessionId, TicketId};
use ignite_core::protocol::cloud::{CloudRoutine, RequestUsage, TokenScope, routine_setting};
use ignite_core::time::Timestamp;

use crate::hub::tokens::{hash, hex};
use crate::{Result, StoreError};

/// How long a code may be traded after it was minted. A session trades it with its first
/// `ignite start`, which comes after the environment's setup (up to about 5 minutes), the
/// repository's session-start hook (up to 7) and, when the container's `ignite` is behind the
/// release ref, a build of it (about 4): 15 minutes let the code expire before a session could
/// start, so it lasts 30.
pub const CODE_SECONDS: f64 = 30.0 * 60.0;

/// How long a work token lasts at most, when nothing ends the ticket's work first.
pub const WORK_SECONDS: f64 = 24.0 * 3600.0;

/// How much longer a report token lasts than the work token traded with it.
pub const REPORT_AFTER_WORK_SECONDS: f64 = 2.0 * 3600.0;

/// How long a row is kept after it expired, for anyone looking into a session afterwards.
pub const KEEP_SECONDS: f64 = 7.0 * 86_400.0;

/// The start of every exchange code.
pub const CODE_PREFIX: &str = "igcc_";

/// The start of every work token.
pub const WORK_PREFIX: &str = "igcw_";

/// The start of every report token.
pub const REPORT_PREFIX: &str = "igcr_";

/// A code as [`mint_code`] gives it, the only time it is seen in clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MintedCode {
    pub code: String,
    pub expires_at: Timestamp,
}

/// The tokens a code was traded for, the only time they are seen in clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exchanged {
    pub session: CloudSessionId,
    pub ticket: TicketId,
    pub work_token: String,
    pub work_expires_at: Timestamp,
    pub report_token: String,
    pub report_expires_at: Timestamp,
}

/// What a valid token allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    /// The token's stored hash, which names it in [`add_digest_bytes`] and [`take_transcript`].
    pub hash: String,
    pub scope: TokenScope,
    pub ticket: TicketId,
    pub session: CloudSessionId,
}

/// Creates the trigger that ends a ticket's cloud work at once whichever route changes the
/// ticket: when it closes (a landing or a close) or loses its assignee (a release), its codes
/// and work tokens are revoked at the ticket's `updated_at`. A trigger is not an additive
/// statement for the migration check, but an older hub build that runs with it only revokes
/// tokens it never reads.
pub(crate) fn create_revoke_trigger(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "CREATE TRIGGER cloud_tokens_end_with_ticket AFTER UPDATE OF status, assignee ON tickets
         WHEN NEW.status = 'closed' OR (OLD.assignee IS NOT NULL AND NEW.assignee IS NULL)
         BEGIN
           UPDATE cloud_tokens SET revoked_at = NEW.updated_at
            WHERE ticket = NEW.id AND scope IN ('code', 'work') AND revoked_at IS NULL;
         END;",
    )?;
    Ok(())
}

/// Replaces the trigger of [`create_revoke_trigger`] with one that also ends a ticket's cloud
/// work when the ticket passes from one assignee to another, as a takeover does: the session
/// then no longer holds it, though the ticket neither closed nor lost its assignee.
pub(crate) fn replace_revoke_trigger(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "DROP TRIGGER IF EXISTS cloud_tokens_end_with_ticket;
         CREATE TRIGGER cloud_tokens_end_with_ticket AFTER UPDATE OF status, assignee ON tickets
         WHEN NEW.status = 'closed'
           OR (OLD.assignee IS NOT NULL AND NEW.assignee IS NOT OLD.assignee)
         BEGIN
           UPDATE cloud_tokens SET revoked_at = NEW.updated_at
            WHERE ticket = NEW.id AND scope IN ('code', 'work') AND revoked_at IS NULL;
         END;",
    )?;
    Ok(())
}

/// The routine the launcher starts `tier`'s sessions from, kept in the hub setting
/// [`routine_setting`]; `None` before the launcher created one.
pub fn routine(conn: &Connection, tier: &str) -> Result<Option<CloudRoutine>> {
    super::meta::get(conn, &routine_setting(tier))
}

/// Records `routine` as the one `tier`'s sessions start from, in place of any before it.
pub fn set_routine(conn: &Connection, tier: &str, routine: &CloudRoutine) -> Result<()> {
    super::meta::put(conn, &routine_setting(tier), routine)
}

/// Mints a code for `ticket`, valid for [`CODE_SECONDS`] from `now`, and ends any code of the
/// ticket not traded yet, so a ticket reserved again has one live code.
pub fn mint_code(conn: &Connection, ticket: &TicketId, now: Timestamp) -> Result<MintedCode> {
    let code = secret(CODE_PREFIX, 16)?;
    let expires_at = now.plus_seconds(CODE_SECONDS);
    conn.execute(
        "UPDATE cloud_tokens SET revoked_at = ?2
          WHERE ticket = ?1 AND scope = 'code' AND used_at IS NULL AND revoked_at IS NULL",
        params![ticket.as_str(), now.to_string()],
    )?;
    conn.execute(
        "INSERT INTO cloud_tokens (hash, scope, ticket, created_at, expires_at)
         VALUES (?1, 'code', ?2, ?3, ?4)",
        params![
            hash(&code),
            ticket.as_str(),
            now.to_string(),
            expires_at.to_string()
        ],
    )?;
    Ok(MintedCode { code, expires_at })
}

/// Records that `session` was started for `ticket`, on the ticket's live code. Returns false
/// when the ticket has no code that can still be traded, so the launcher abandons the session.
pub fn register_session(
    conn: &Connection,
    ticket: &TicketId,
    session: &CloudSessionId,
    now: Timestamp,
) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE cloud_tokens SET session = ?2
          WHERE ticket = ?1 AND scope = 'code' AND used_at IS NULL AND revoked_at IS NULL
            AND expires_at > ?3",
        params![ticket.as_str(), session.as_str(), now.to_string()],
    )?;
    Ok(changed > 0)
}

/// The session registered on `ticket`'s live code: the outer `None` when the ticket has no code
/// that can still be traded, the inner one when no session is registered on it yet.
pub fn code_session(
    conn: &Connection,
    ticket: &TicketId,
    now: Timestamp,
) -> Result<Option<Option<String>>> {
    Ok(conn
        .query_row(
            "SELECT session FROM cloud_tokens
              WHERE ticket = ?1 AND scope = 'code' AND used_at IS NULL AND revoked_at IS NULL
                AND expires_at > ?2",
            params![ticket.as_str(), now.to_string()],
            |row| row.get(0),
        )
        .optional()?)
}

/// Trades `code` for a work and a report token. `None` when the code is unknown, was traded
/// before, has expired or was revoked, or no session was registered for it.
pub fn exchange(conn: &mut Connection, code: &str, now: Timestamp) -> Result<Option<Exchanged>> {
    if !code.starts_with(CODE_PREFIX) {
        return Ok(None);
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let code_hash = hash(code);
    let found: Option<(String, Option<String>, String)> = tx
        .query_row(
            "SELECT ticket, session, expires_at FROM cloud_tokens
              WHERE hash = ?1 AND scope = 'code' AND used_at IS NULL AND revoked_at IS NULL",
            [&code_hash],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((ticket, Some(session), expires_at)) = found else {
        return Ok(None);
    };
    if parse_time(&expires_at)? <= now {
        return Ok(None);
    }
    tx.execute(
        "UPDATE cloud_tokens SET used_at = ?2 WHERE hash = ?1",
        params![code_hash, now.to_string()],
    )?;
    let work_token = secret(WORK_PREFIX, 32)?;
    let report_token = secret(REPORT_PREFIX, 32)?;
    let work_expires_at = now.plus_seconds(WORK_SECONDS);
    let report_expires_at = work_expires_at.plus_seconds(REPORT_AFTER_WORK_SECONDS);
    for (token, scope, expires) in [
        (&work_token, "work", work_expires_at),
        (&report_token, "report", report_expires_at),
    ] {
        tx.execute(
            "INSERT INTO cloud_tokens (hash, scope, ticket, session, code, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                hash(token),
                scope,
                ticket,
                session,
                code_hash,
                now.to_string(),
                expires.to_string()
            ],
        )?;
    }
    tx.commit()?;
    Ok(Some(Exchanged {
        session: parse_session(&session)?,
        ticket: parse_ticket(&ticket)?,
        work_token,
        work_expires_at,
        report_token,
        report_expires_at,
    }))
}

/// A token's ticket, session, expiry, revocation and the hash of the code it was traded for.
type TokenRow = (String, String, String, Option<String>, Option<String>);

/// What `token` allows at `now`, or `None` for a token the hub never minted, one that expired or
/// was revoked, and a report token whose work token ended more than
/// [`REPORT_AFTER_WORK_SECONDS`] before.
pub fn verify(conn: &Connection, token: &str, now: Timestamp) -> Result<Option<Grant>> {
    let scope = if token.starts_with(WORK_PREFIX) {
        TokenScope::Work
    } else if token.starts_with(REPORT_PREFIX) {
        TokenScope::Report
    } else {
        return Ok(None);
    };
    let token_hash = hash(token);
    let found: Option<TokenRow> = conn
        .query_row(
            "SELECT ticket, session, expires_at, revoked_at, code FROM cloud_tokens
              WHERE hash = ?1 AND scope = ?2",
            params![token_hash, scope_name(scope)],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let Some((ticket, session, expires_at, revoked_at, code)) = found else {
        return Ok(None);
    };
    if revoked_at.is_some() || parse_time(&expires_at)? <= now {
        return Ok(None);
    }
    if scope == TokenScope::Report {
        let work: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT expires_at, revoked_at FROM cloud_tokens
                  WHERE code = ?1 AND scope = 'work'",
                [code],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((work_expires, work_revoked)) = work else {
            return Ok(None);
        };
        let ended = parse_time(work_revoked.as_deref().unwrap_or(&work_expires))?;
        if ended.plus_seconds(REPORT_AFTER_WORK_SECONDS) <= now {
            return Ok(None);
        }
    }
    Ok(Some(Grant {
        hash: token_hash,
        scope,
        ticket: parse_ticket(&ticket)?,
        session: parse_session(&session)?,
    }))
}

/// Counts `bytes` more digest text against the report token `grant_hash`. Returns false, and
/// counts nothing, when that would take it over `cap` bytes.
pub fn add_digest_bytes(conn: &Connection, grant_hash: &str, bytes: u64, cap: u64) -> Result<bool> {
    add_bytes(conn, "digest_bytes", "report", grant_hash, bytes, cap)
}

/// Counts a bundle of `bytes` more saved work against the work token `grant_hash`. Returns
/// false, and counts nothing, when that would take it over `cap` bytes.
pub fn add_bundle_bytes(conn: &Connection, grant_hash: &str, bytes: u64, cap: u64) -> Result<bool> {
    add_bytes(conn, "bundle_bytes", "work", grant_hash, bytes, cap)
}

fn add_bytes(
    conn: &Connection,
    column: &str,
    scope: &str,
    grant_hash: &str,
    bytes: u64,
    cap: u64,
) -> Result<bool> {
    let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
    let cap = i64::try_from(cap).unwrap_or(i64::MAX);
    let changed = conn.execute(
        &format!(
            "UPDATE cloud_tokens SET {column} = {column} + ?2
              WHERE hash = ?1 AND scope = ?4 AND {column} + ?2 <= ?3"
        ),
        params![grant_hash, bytes, cap, scope],
    )?;
    Ok(changed > 0)
}

/// Records that an attached `ignite` command running `verb` in `grant`'s session reported
/// progress at `now`, on the work token itself, so the report can only describe the token's own
/// session and ticket. Only the latest report is kept. Returns false for a token that is not a
/// work token.
pub fn record_progress(
    conn: &Connection,
    grant: &Grant,
    verb: &str,
    now: Timestamp,
) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE cloud_tokens SET progress_at = ?2, progress_verb = ?3
          WHERE hash = ?1 AND scope = 'work'",
        params![grant.hash, now.to_string(), verb],
    )?;
    Ok(changed > 0)
}

/// Records that a bundle sent with the work token `grant_hash` was pushed to the ticket's
/// saved-work ref, in the token's `used_at`, which a work token uses for nothing else.
pub fn mark_bundle_pushed(conn: &Connection, grant_hash: &str, now: Timestamp) -> Result<()> {
    conn.execute(
        "UPDATE cloud_tokens SET used_at = ?2 WHERE hash = ?1 AND scope = 'work'",
        params![grant_hash, now.to_string()],
    )?;
    Ok(())
}

/// Whether a bundle sent with the work token `grant_hash` was pushed (see
/// [`mark_bundle_pushed`]).
pub fn bundle_pushed(conn: &Connection, grant_hash: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM cloud_tokens
          WHERE hash = ?1 AND scope = 'work' AND used_at IS NOT NULL)",
        [grant_hash],
        |row| row.get(0),
    )?)
}

/// Whether `session` pushed a bundle of `ticket`'s saved work with any work token it was given
/// for the ticket, revoked or not (see [`mark_bundle_pushed`]). The launcher's give-back of a
/// silent session asks this to name the saved work in its note.
pub fn session_bundle_pushed(
    conn: &Connection,
    ticket: &TicketId,
    session: &CloudSessionId,
) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM cloud_tokens
          WHERE ticket = ?1 AND session = ?2 AND scope = 'work' AND used_at IS NOT NULL)",
        params![ticket.as_str(), session.as_str()],
        |row| row.get(0),
    )?)
}

/// How many comments `session` wrote on `ticket`, and their total length in bytes, which a
/// cloud session's comments are capped by.
pub fn session_comments(
    conn: &Connection,
    ticket: &TicketId,
    session: &CloudSessionId,
) -> Result<(u64, u64)> {
    let (count, bytes): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(length(CAST(text AS BLOB))), 0) FROM comments
          WHERE ticket = ?1 AND author = ?2",
        params![ticket.as_str(), session.as_str()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok((
        u64::try_from(count).unwrap_or(0),
        u64::try_from(bytes).unwrap_or(0),
    ))
}

/// How many model requests' usage `session` has stored, which a cloud session's usage is
/// capped by.
pub fn session_usage_rows(conn: &Connection, session: &CloudSessionId) -> Result<u64> {
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM cloud_usage WHERE session = ?1",
        [session.as_str()],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Takes the one transcript the report token `grant_hash` may send. Returns false when it was
/// taken before. A caller that then fails to store the transcript gives it back with
/// [`give_back_transcript`].
pub fn take_transcript(conn: &Connection, grant_hash: &str, now: Timestamp) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE cloud_tokens SET used_at = ?2
          WHERE hash = ?1 AND scope = 'report' AND used_at IS NULL",
        params![grant_hash, now.to_string()],
    )?;
    Ok(changed > 0)
}

/// Undoes [`take_transcript`] after a transcript that could not be stored.
pub fn give_back_transcript(conn: &Connection, grant_hash: &str) -> Result<()> {
    conn.execute(
        "UPDATE cloud_tokens SET used_at = NULL WHERE hash = ?1 AND scope = 'report'",
        [grant_hash],
    )?;
    Ok(())
}

/// Ends the codes and work tokens of tickets that are closed, or neither reserved nor
/// assigned, such as a reservation given back before it was claimed or one that lapsed.
/// Returns how many it ended. The trigger on `tickets` ends most of them at once; this catches
/// the changes that trigger cannot see, such as a deleted reservation.
pub fn revoke_unheld(conn: &Connection, now: Timestamp) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE cloud_tokens SET revoked_at = ?1
          WHERE scope IN ('code', 'work') AND revoked_at IS NULL
            AND NOT (scope = 'code' AND used_at IS NOT NULL)
            AND NOT EXISTS (SELECT 1 FROM reservations r WHERE r.ticket = cloud_tokens.ticket)
            AND NOT EXISTS (SELECT 1 FROM tickets t WHERE t.id = cloud_tokens.ticket
                              AND t.status <> 'closed' AND t.assignee IS NOT NULL)",
        [now.to_string()],
    )?)
}

/// Deletes codes and tokens that expired more than [`KEEP_SECONDS`] before `now`, with the
/// usage of sessions whose tokens are all gone. Returns how many tokens it deleted.
pub fn delete_expired(conn: &Connection, now: Timestamp) -> Result<usize> {
    let cutoff = now.plus_seconds(-KEEP_SECONDS).to_string();
    let deleted = conn.execute("DELETE FROM cloud_tokens WHERE expires_at < ?1", [&cutoff])?;
    conn.execute(
        "DELETE FROM cloud_usage WHERE stored_at < ?1
            AND NOT EXISTS (SELECT 1 FROM cloud_tokens c WHERE c.session = cloud_usage.session)",
        [&cutoff],
    )?;
    Ok(deleted)
}

/// How many tickets have a cloud session at work, or about to be: a live code or a work token
/// not yet ended. The cloud's cap counts these.
pub fn open_sessions(conn: &Connection, now: Timestamp) -> Result<u32> {
    Ok(conn.query_row(
        "SELECT count(DISTINCT ticket) FROM cloud_tokens
          WHERE scope IN ('code', 'work') AND revoked_at IS NULL AND expires_at > ?1
            AND NOT (scope = 'code' AND used_at IS NOT NULL)",
        [now.to_string()],
        |row| row.get(0),
    )?)
}

/// Stores the token use of `requests` that `grant`'s session reported, and returns how many
/// were new: a request the hub already has is left as it was.
pub fn record_usage(
    conn: &Connection,
    grant: &Grant,
    requests: &[RequestUsage],
    now: Timestamp,
) -> Result<u32> {
    let tx = conn.unchecked_transaction()?;
    let mut stored = 0;
    for request in requests {
        let count = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        stored += tx.execute(
            "INSERT OR IGNORE INTO cloud_usage
               (session, request, ticket, model, at, input_tokens, output_tokens,
                cache_creation_input_tokens, cache_read_input_tokens, stored_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                grant.session.as_str(),
                request.request,
                grant.ticket.as_str(),
                request.model,
                request.at.to_string(),
                count(request.input_tokens),
                count(request.output_tokens),
                count(request.cache_creation_input_tokens),
                count(request.cache_read_input_tokens),
                now.to_string()
            ],
        )?;
    }
    tx.commit()?;
    Ok(u32::try_from(stored).unwrap_or(u32::MAX))
}

/// The input, output, cache-write and cache-read tokens the cloud sessions of `ticket` reported.
pub fn ticket_usage(conn: &Connection, ticket: &str) -> Result<[u64; 4]> {
    let sums: [i64; 4] = conn.query_row(
        "SELECT coalesce(sum(input_tokens), 0), coalesce(sum(output_tokens), 0),
                coalesce(sum(cache_creation_input_tokens), 0),
                coalesce(sum(cache_read_input_tokens), 0)
           FROM cloud_usage WHERE ticket = ?1",
        [ticket],
        |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?]),
    )?;
    Ok(sums.map(|n| u64::try_from(n).unwrap_or(0)))
}

/// `prefix` and `bytes` random bytes in lowercase hex.
fn secret(prefix: &str, bytes: usize) -> Result<String> {
    let mut random = vec![0_u8; bytes];
    getrandom::getrandom(&mut random)
        .map_err(|error| StoreError::Invalid(format!("no random numbers: {error}")))?;
    Ok(format!("{prefix}{}", hex(&random)))
}

fn scope_name(scope: TokenScope) -> &'static str {
    match scope {
        TokenScope::Work => "work",
        TokenScope::Report => "report",
    }
}

fn parse_time(text: &str) -> Result<Timestamp> {
    Timestamp::parse(text).map_err(|error| StoreError::Invalid(format!("cloud_tokens: {error}")))
}

fn parse_ticket(text: &str) -> Result<TicketId> {
    TicketId::new(text).map_err(|error| StoreError::Invalid(format!("cloud_tokens: {error}")))
}

fn parse_session(text: &str) -> Result<CloudSessionId> {
    CloudSessionId::new(text).map_err(|error| StoreError::Invalid(format!("cloud_tokens: {error}")))
}

#[cfg(test)]
#[path = "cloud_tokens_tests.rs"]
mod tests;
