//! Detecting kinds of automatic tickets that keep closing with no result, and holding back new
//! tickets of such a kind until a worker has looked at why.
//!
//! On 2026-12-03 the justiciar filed a `loop` alert about the machine cygnus, a worker claimed
//! it, found nothing to do and closed it, and the next report filed it again, three times over.
//! Each worker's turn cost real time and changed nothing. This module notices that pattern for
//! any kind of automatic ticket and files one ticket about the filer instead.
//!
//! - **Kind.** An automatic ticket's kind is [`Signature::kind`] of its stored fault: its
//!   category, with a justiciar fault's subject up to its first `:` or `@` added.
//! - **No result.** A close counts as having no result when a worker claimed the ticket after
//!   its previous close, nothing landed between that claim and the close, and the session that
//!   closed it changed no other ticket in between (the `history` table's `actor`). A close with
//!   no claim before it (upkeep saw the fault clear, or a person closed it unclaimed) is not
//!   counted either way. A landing, or a change to another ticket such as a graph repair, is a
//!   result.
//! - **Trigger.** When the last [`RUN`] counted closes of one kind in [`WINDOW_SECONDS`] all have
//!   no result, upkeep files one P1 ticket of category [`CATEGORY`] whose subject is the kind.
//!   Only closes after the newest such ticket for the kind closed count, and none count while
//!   one is open, so a kind has at most one at a time.
//! - **Suppression.** While that ticket is open, and for [`QUIET_SECONDS`] after it closes with
//!   nothing landed, [`super::filing`] files no new ticket of the kind and reopens none: each
//!   report is recorded in the loop ticket's [`SUPPRESSED_KEY`] metadata, without a comment.
//!   Open tickets of the kind still take their comments. A suppressed report filed at priority
//!   0 raises the loop ticket to P0, reopening it if it closed, and adds one comment naming the
//!   report, so an emergency is never silent.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use ignite_core::protocol::tickets::{Operation, Status, Ticket, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::tickets;

use super::filing::{self, FILERS_KEY, Filed, Filing, SIGNATURE_KEY, UPKEEP};
use super::parse_time;
use super::signature::{Signature, kind};

/// The fault category, and the label, of a ticket about a kind that keeps closing with no
/// result. The detector never counts tickets of this kind.
pub const CATEGORY: &str = "filing-loop";

/// How many counted closes in a row with no result file a loop ticket.
pub const RUN: usize = 3;

/// How far back the detector looks for closes: 30 days.
pub const WINDOW_SECONDS: f64 = 30.0 * 86_400.0;

/// How long after a loop ticket closes with nothing landed its kind stays held back: 7 days,
/// so a worker's change to the filer has time to reach the hub before reports file again.
pub const QUIET_SECONDS: f64 = 7.0 * 86_400.0;

/// The loop ticket's metadata key that records the reports it held back:
/// `{count, newest, sightings: [{at, evidence, title}]}`.
pub const SUPPRESSED_KEY: &str = "ignite_suppressed";

/// How many of the newest held-back reports a loop ticket lists.
const SUPPRESSED_KEPT: usize = 20;

/// One close of an automatic ticket.
#[derive(Clone, Debug)]
struct Close {
    ticket: String,
    title: String,
    reason: String,
    category: String,
    filers: Vec<String>,
    at: Timestamp,
    /// The close follows a claim and either something landed or the closing session changed
    /// another ticket in between.
    result: bool,
}

/// Files a loop ticket for each kind whose last [`RUN`] counted closes had no result.
pub fn file(conn: &mut Connection, now: Timestamp) -> Result<Vec<Filed>> {
    let mut filed = Vec::new();
    for (kind, closes) in counted_closes(conn, now)? {
        let newest = newest_loop(conn, &kind)?;
        if newest.as_ref().is_some_and(|t| t.status != Status::Closed) {
            continue;
        }
        let after = newest.and_then(|t| t.closed_at);
        let recent: Vec<&Close> = closes
            .iter()
            .filter(|close| after.is_none_or(|at| close.at > at))
            .collect();
        let Some(start) = recent.len().checked_sub(RUN) else {
            continue;
        };
        let last = &recent[start..];
        if last.iter().all(|close| !close.result) {
            filed.push(filing::file(conn, UPKEEP, &loop_filing(&kind, last), now)?);
        }
    }
    Ok(filed)
}

/// When a loop ticket holds back new tickets of `filing`'s kind, the operations that record
/// the report on that ticket instead. The first operation names the loop ticket.
pub(super) fn suppression(
    conn: &Connection,
    filing: &Filing,
    now: Timestamp,
) -> Result<Option<Vec<Operation>>> {
    if filing.signature.category == CATEGORY {
        return Ok(None);
    }
    let kind = filing.signature.kind();
    let Some(held) = newest_loop(conn, &kind)? else {
        return Ok(None);
    };
    let closed = held.status == Status::Closed;
    let quiet = held.landed.is_none()
        && held
            .closed_at
            .is_some_and(|at| now.seconds_since(at) < QUIET_SECONDS);
    if closed && !quiet {
        return Ok(None);
    }
    let id = held.id.to_string();
    let title = filing.fields.title.clone().unwrap_or_default();
    let record = held.metadata.get(SUPPRESSED_KEY);
    let count = record
        .and_then(|r| r.get("count"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let mut sightings: Vec<Value> = record
        .and_then(|r| r.get("sightings"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    sightings.push(json!({"at": now, "evidence": filing.evidence, "title": title}));
    sightings.drain(..sightings.len().saturating_sub(SUPPRESSED_KEPT));
    let record = json!({"count": count + 1, "newest": now, "sightings": sightings});
    let emergency = filing.fields.priority == Some(0);
    let mut ops = Vec::new();
    if emergency && closed {
        ops.push(Operation::Reopen { id: id.clone() });
    }
    ops.push(Operation::Update {
        id: id.clone(),
        set: (emergency && held.priority != 0).then(|| TicketFields {
            priority: Some(0),
            ..TicketFields::default()
        }),
        add_labels: Vec::new(),
        remove_labels: Vec::new(),
        set_meta: BTreeMap::from([(SUPPRESSED_KEY.to_owned(), record)]),
        unset_meta: Vec::new(),
    });
    if emergency {
        ops.push(Operation::Comment {
            id,
            text: format!(
                "A P0 report of kind `{kind}` arrived while this ticket holds that kind back, so \
                 Ignite filed no ticket for it and raised this one to P0. The report was \
                 \"{title}\" (evidence `{}`):\n\n{}",
                filing.evidence,
                filing.fields.body.as_deref().unwrap_or_default()
            ),
        });
    }
    Ok(Some(ops))
}

/// The signature of the loop ticket for `kind`.
fn loop_signature(kind: &str) -> Signature {
    Signature::of_subject(kind, CATEGORY)
}

/// The newest loop ticket for `kind`, open or closed. The `tickets_signature` index serves the
/// lookup, which runs on every report that would file a new ticket.
fn newest_loop(conn: &Connection, kind: &str) -> Result<Option<Ticket>> {
    let id: Option<String> = conn
        .query_row(
            &format!(
                "SELECT id FROM tickets WHERE json_extract(metadata, '$.{SIGNATURE_KEY}') = ?1
                 ORDER BY created_at DESC, id DESC LIMIT 1"
            ),
            [loop_signature(kind).key()],
            |row| row.get(0),
        )
        .optional()?;
    match id {
        Some(id) => tickets::load(conn, &id),
        None => Ok(None),
    }
}

/// Every counted close of an automatic ticket in the last [`WINDOW_SECONDS`], by kind, oldest
/// first. One query reads each close with the claim before it; a second, served by the
/// `history_actor` index, asks whether the closing session changed another ticket meanwhile.
fn counted_closes(conn: &Connection, now: Timestamp) -> Result<BTreeMap<String, Vec<Close>>> {
    let cutoff = now.plus_seconds(-WINDOW_SECONDS).to_string();
    let rows = {
        let mut select = conn.prepare(
            "SELECT t.id, t.title, t.metadata ->> '$.ignite_fault.category',
                    COALESCE(t.metadata ->> '$.ignite_fault.subject', ''),
                    t.metadata ->> ?2, h.seq, h.actor, h.at,
                    COALESCE(h.change ->> '$.close_reason[1]', ''),
                    (SELECT max(c.seq) FROM history c
                     WHERE c.ticket = t.id AND c.seq < h.seq
                       AND c.change ->> '$.claimed_at[1]' IS NOT NULL
                       AND c.seq > COALESCE((SELECT max(p.seq) FROM history p
                                             WHERE p.ticket = t.id AND p.seq < h.seq
                                               AND p.change ->> '$.status[1]' = 'closed'), -1))
             FROM tickets t JOIN history h ON h.ticket = t.id
             WHERE t.updated_at >= ?1 AND t.metadata ->> '$.ignite_fault.category' IS NOT NULL
               AND t.metadata ->> '$.ignite_fault.category' != ?3
               AND h.at >= ?1 AND h.change ->> '$.status[1]' = 'closed'",
        )?;
        select
            .query_map(
                params![cutoff, format!("$.{FILERS_KEY}"), CATEGORY],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, String>(8)?,
                        row.get::<_, Option<i64>>(9)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut changed_meanwhile = conn.prepare(
        "SELECT EXISTS (SELECT 1 FROM history WHERE actor = ?1 AND seq > ?2 AND seq < ?3
                                                AND ticket != ?4)
             OR EXISTS (SELECT 1 FROM history WHERE ticket = ?4 AND seq > ?2 AND seq <= ?3
                                                AND change ->> '$.landed_at[1]' IS NOT NULL)",
    )?;
    let mut by_kind: BTreeMap<String, Vec<Close>> = BTreeMap::new();
    for (ticket, title, category, subject, filers, seq, actor, at, reason, claim) in rows {
        let Some(claim) = claim else { continue };
        let result: bool =
            changed_meanwhile.query_row(params![actor, claim, seq, ticket], |row| row.get(0))?;
        let filers = filers
            .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
            .unwrap_or_default();
        by_kind
            .entry(kind(&category, &subject))
            .or_default()
            .push(Close {
                ticket,
                title,
                reason,
                category,
                filers,
                at: parse_time(&at)?,
                result,
            });
    }
    for closes in by_kind.values_mut() {
        closes.sort_by_key(|close| close.at);
    }
    Ok(by_kind)
}

/// The loop ticket for `kind`, listing the closes that filed it.
fn loop_filing(kind: &str, closes: &[&Close]) -> Filing {
    let listed: Vec<String> = closes
        .iter()
        .map(|close| {
            format!(
                "- {} \"{}\" (fault category `{}`, filed by {}), closed: {}",
                close.ticket,
                close.title,
                close.category,
                close.filers.join(", "),
                close.reason
            )
        })
        .collect();
    let category = closes.first().map_or("", |close| close.category.as_str());
    let body = format!(
        "Workers claimed {RUN} automatic tickets of kind `{kind}` in a row and closed each with \
         nothing landed and no change to any other ticket:\n\n{}\n\n\
         Find out why this kind keeps being filed with nothing to do, then change or delete the \
         filer so it stops. The filer is the hub code that files tickets of fault category \
         `{category}`. If the alert is right and the workers were wrong, say so in the filer's \
         comments and in this ticket's close reason.\n\n\
         While this ticket is open, and for 7 days after it closes with nothing landed, Ignite \
         files no new ticket of this kind and records each report in this ticket's \
         `{SUPPRESSED_KEY}` metadata instead.",
        listed.join("\n")
    );
    let evidence: Vec<&str> = closes.iter().map(|close| close.ticket.as_str()).collect();
    Filing {
        signature: loop_signature(kind),
        evidence: evidence.join(","),
        fields: TicketFields {
            title: Some(format!(
                "Automatic `{kind}` tickets keep closing with no result"
            )),
            body: Some(body),
            ticket_type: Some(TicketType::Bug),
            priority: Some(1),
            labels: Some(vec![
                CATEGORY.to_owned(),
                filing::HUB_LABEL.to_owned(),
                "tier:high".to_owned(),
            ]),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: true,
        person: false,
    }
}

#[cfg(test)]
#[path = "filing_loops_tests.rs"]
mod tests;
