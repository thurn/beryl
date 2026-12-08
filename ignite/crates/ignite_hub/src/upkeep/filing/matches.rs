//! Loading the tickets a report may match: every ticket with its signature, or the open
//! exploration tickets, and reopening a matching ticket for a returning fault.

use std::collections::BTreeMap;

use rusqlite::{Connection, params};
use serde_json::Value;

use ignite_core::protocol::tickets::{Operation, Status, TicketFields};
use ignite_core::time::Timestamp;
use ignite_store::{Result, StoreError};

use super::{
    AUTO_CLOSED_KEY, Author, CLEARED_SINCE_KEY, Filing, PENDING_EXPLORATION_LIMIT, RETURNS_KEY,
    SIGHTINGS_KEY, SIGNATURE_KEY, STATUS_BEFORE_KEY, new_blocked_tips, new_wait_scope,
    sighting_meta, strings,
};
use crate::upkeep::clearing_kinds::{BUILD_FAILED_CATEGORY, settle_until};

/// A ticket a report may land on, with the sightings it already holds.
pub(in crate::upkeep) struct Match {
    pub(super) id: String,
    pub(super) closed: bool,
    /// When the ticket was closed, by anyone; `None` while it is not closed.
    pub(super) closed_at: Option<Timestamp>,
    pub(super) pending: bool,
    pub(super) labels: Vec<String>,
    pub(super) sightings: Vec<String>,
    pub(super) metadata: BTreeMap<String, Value>,
}

impl Match {
    /// Upkeep must carry forward a declared fleet requirement when it reuses a repair.
    pub(super) fn new_fleet_need(&self, filing: &Filing) -> Option<String> {
        let label = "needs:fleet";
        let labels = filing.fields.labels.as_deref().unwrap_or_default();
        (labels.iter().any(|item| item == label) && !self.labels.iter().any(|item| item == label))
            .then(|| label.to_owned())
    }

    /// Updates routing for an already recorded sighting without adding another comment.
    pub(super) fn refresh_fleet_need(&self, filing: &Filing) -> Option<Operation> {
        Some(Operation::Update {
            id: self.id.clone(),
            set: None,
            add_labels: vec![self.new_fleet_need(filing)?],
            remove_labels: Vec::new(),
            set_meta: BTreeMap::new(),
            unset_meta: Vec::new(),
        })
    }
}

/// The ticket that already holds this evidence, when the report changes nothing. A ticket that
/// upkeep closed after its fault cleared does not count. Reports can use the same evidence
/// when a lasting fault returns, such as an epic becoming stuck again. New routing or wait
/// requirements on the open ticket still need to be recorded for dispatch.
pub(super) fn known<'a>(
    matches: &'a [Match],
    live: Option<&'a Match>,
    filing: &Filing,
) -> Option<&'a Match> {
    if live.is_some_and(|open| {
        new_blocked_tips(open, filing).is_some()
            || new_wait_scope(open, filing).is_some()
            || open.new_fleet_need(filing).is_some()
    }) {
        return None;
    }
    let holds = |ticket: &&Match| {
        ticket.sightings.contains(&filing.evidence)
            && !(ticket.closed && ticket.metadata.contains_key(AUTO_CLOSED_KEY))
    };
    live.filter(holds).or_else(|| matches.iter().find(holds))
}

/// Every ticket with this signature, open or closed, newest first. Closed tickets are loaded
/// with their sightings so that evidence a closed ticket already holds is never filed again.
/// The `tickets_signature` index serves the lookup, which runs on every report.
pub(super) fn matching(conn: &Connection, key: &str) -> Result<Vec<Match>> {
    load_matches(
        conn,
        "json_extract(metadata, '$.ignite_signature') = ?1",
        key,
    )
}

/// Released tickets only participate in retry detection. Their scope stays fixed after approval.
pub(super) fn exploration_matches(conn: &Connection) -> Result<Vec<Match>> {
    load_matches(
        conn,
        "status != 'closed' AND json_extract(metadata, '$.ignite_fault.category') = ?1",
        "found",
    )
}

/// Older exploration tickets stored the replay and commit without the diagnostic signature.
pub(super) fn saw_exploration(ticket: &Match, evidence: &str, key: &str) -> bool {
    let legacy = evidence.split_once(':').map(|(_, replay)| replay);
    let same_fault = ticket.metadata.get(SIGNATURE_KEY).and_then(Value::as_str) == Some(key);
    ticket
        .sightings
        .iter()
        .any(|seen| seen == evidence || (same_fault && Some(seen.as_str()) == legacy))
}

/// Keep a family together while a pending ticket covers it. When all slots are occupied,
/// put a new family on the ticket with the fewest recorded sightings.
pub(super) fn pending_exploration<'a>(
    matches: &'a [Match],
    family_label: &str,
) -> Option<&'a Match> {
    let pending = matches.iter().filter(|ticket| ticket.pending);
    pending
        .clone()
        .find(|ticket| ticket.labels.iter().any(|label| label == family_label))
        .or_else(|| {
            (pending.clone().count() >= PENDING_EXPLORATION_LIMIT)
                .then(|| pending.min_by_key(|ticket| ticket.sightings.len()))
                .flatten()
        })
}

pub(super) fn load_matches(conn: &Connection, condition: &str, value: &str) -> Result<Vec<Match>> {
    let mut select = conn.prepare_cached(&format!(
        "SELECT id, status, labels, metadata, closed_at FROM tickets
         WHERE {condition}
         ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = select
        .query_map(params![value], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(id, status, labels, metadata, closed_at)| {
            parse_match(id, &status, &labels, metadata, closed_at)
        })
        .collect()
}

/// Every open ticket carrying `label`, oldest first, paired with its title and body.
pub(in crate::upkeep) fn open_with_label(
    conn: &Connection,
    label: &str,
) -> Result<Vec<(Match, String, String)>> {
    let mut select = conn.prepare_cached(
        "SELECT id, status, labels, metadata, closed_at, title, body FROM tickets
         WHERE status != 'closed'
           AND EXISTS (SELECT 1 FROM json_each(labels) WHERE value = ?1)
         ORDER BY created_at ASC, id ASC",
    )?;
    let rows = select
        .query_map(params![label], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(id, status, labels, metadata, closed_at, title, body)| {
            Ok((
                parse_match(id, &status, &labels, metadata, closed_at)?,
                title.unwrap_or_default(),
                body.unwrap_or_default(),
            ))
        })
        .collect()
}

fn parse_match(
    id: String,
    status: &str,
    labels: &str,
    metadata: Option<String>,
    closed_at: Option<String>,
) -> Result<Match> {
    let labels = serde_json::from_str(labels)
        .map_err(|error| StoreError::Invalid(format!("labels of {id}: {error}")))?;
    let metadata: BTreeMap<String, Value> = match metadata {
        Some(json) => serde_json::from_str(&json)
            .map_err(|error| StoreError::Invalid(format!("metadata of {id}: {error}")))?,
        None => BTreeMap::new(),
    };
    let closed = status == "closed";
    let closed_at = match closed_at.filter(|_| closed) {
        Some(at) => Some(
            Timestamp::parse(&at)
                .map_err(|error| StoreError::Invalid(format!("closed_at of {id}: {error}")))?,
        ),
        None => None,
    };
    Ok(Match {
        closed,
        closed_at,
        pending: status == "pending_approval",
        id,
        labels,
        sightings: strings(&metadata, SIGHTINGS_KEY),
        metadata,
    })
}

/// Reopens a recently closed ticket with the new sighting as a comment. A ticket that upkeep
/// closed when its fault cleared goes back to the status it had. Any other ticket reopens
/// `open` for a released report and `pending_approval` for one that is not.
pub(super) fn reopen(
    ticket: &Match,
    filing: &Filing,
    author: Author,
    now: Timestamp,
) -> Vec<Operation> {
    let body = filing.fields.body.clone().unwrap_or_default();
    let why = if ticket.metadata.contains_key(AUTO_CLOSED_KEY) {
        "The fault came back after Ignite closed this ticket as cleared, so Ignite reopened it."
    } else {
        "The fault came back with new evidence within a week of this ticket being closed, so \
         Ignite reopened it."
    };
    let mut meta = sighting_meta(ticket, filing, author, now);
    // A returning build failure can clear on the next tip again.
    let defer_until = if filing.signature.category == BUILD_FAILED_CATEGORY {
        settle_until(filing, &mut meta, now).map(Some)
    } else {
        None
    };
    let returns = ticket
        .metadata
        .get(RETURNS_KEY)
        .and_then(Value::as_u64)
        .unwrap_or(0);
    meta.insert(RETURNS_KEY.to_owned(), Value::from(returns + 1));
    // Reopening makes a ticket `open`; one closed before a person released it goes back to
    // waiting for that release, unless the fault now holds `master` back. A ticket a person or
    // worker closed has no recorded status, and a report that is not released waits for a
    // person's release as a new ticket would.
    let status = match ticket.metadata.get(STATUS_BEFORE_KEY) {
        Some(value) => serde_json::from_value::<Status>(value.clone()).ok(),
        None => Some(Status::PendingApproval),
    }
    .filter(|status| *status != Status::Open)
    .filter(|status| !(filing.released && *status == Status::PendingApproval));
    vec![
        Operation::Reopen {
            id: ticket.id.clone(),
        },
        Operation::Update {
            id: ticket.id.clone(),
            set: Some(TicketFields {
                status,
                defer_until,
                title: filing.fields.title.clone(),
                body: filing.fields.body.clone(),
                ..TicketFields::default()
            }),
            add_labels: ticket.new_fleet_need(filing).into_iter().collect(),
            remove_labels: Vec::new(),
            set_meta: meta,
            unset_meta: vec![
                AUTO_CLOSED_KEY.to_owned(),
                STATUS_BEFORE_KEY.to_owned(),
                CLEARED_SINCE_KEY.to_owned(),
            ],
        },
        Operation::Comment {
            id: ticket.id.clone(),
            text: format!("{why}\n\n{body}"),
        },
    ]
}
