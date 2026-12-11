//! Justiciar tickets: P0 tickets for an emergency that stops work and that no ordinary ticket
//! will fix. New justiciar roots get `J` IDs. The dispatch queue offers tickets carrying the
//! `justiciar` label first. They use `tier:opus` because the session has to diagnose the problem
//! and may change anything to end it (`ignite guide justiciar`).
//!
//! Sources:
//!
//! - A report (`POST /justiciar`) from a daemon that saw Ignite crash or one of its loops keep
//!   failing, or from a session that ran `ignite justiciar "<reason>"` ([`report`]).
//! - Upkeep, when `master` has not moved for [`MASTER_LAG_SECONDS`] although commits landed
//!   on `staging` ([`master_lag`]). Tip verification is the only thing that moves `master`, so
//!   when it is stuck, for any reason, nothing reaches `master` and no fix to Ignite itself is
//!   released from it. Upkeep tells regression tickets whose work is progressing how long
//!   `master` has waited, and files a justiciar ticket for each whose work has stalled.
//!   A stuck landing whose justiciar ticket was closed less than [`MASTER_LAG_SECONDS`] ago
//!   gives that worker's fix time to reach the verified branch.
//! - Upkeep, when a machine stays stuck on a resource ([`super::resource_stalls`]).
//! - The dispatch routes, when different sessions have released one ticket
//!   ([`ignite_store::hub::releases::HOLD_AFTER_SESSIONS`] of them) and the hub stops offering
//!   it ([`released_repeatedly`]). Each worker met an obstacle in the ticket itself, so a
//!   justiciar fixes the ticket rather than another worker trying it.
//!
//! Every filing goes through [`filing`] with a signature of its subject, so a repeated sighting
//! adds a comment to the open ticket and never a second ticket. Every justiciar ticket is filed
//! released ([`Filing::released`]): an emergency that stops work cannot wait for a person to
//! release its ticket.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use ignite_core::ids::{MachineId, TicketId};
use ignite_core::pins::machine_label;
use ignite_core::protocol::hub::{JusticiarCleared, JusticiarRecovery, JusticiarReport};
use ignite_core::protocol::tickets::{Status, Ticket, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::hub::releases::Releases;
use ignite_store::hub::tickets;
use ignite_store::{Result, StoreError};

use super::clearing;
use super::clearing_kinds::{Verdict, sighted_at};
use super::filing::{
    self, Author, FAULT_KEY, Filed, Filing, SETTLE_UNTIL_KEY, SIGHTINGS_KEY, UPKEEP,
};
use super::signature::Signature;
use super::{
    parse_time,
    regression_stalls::{self, Stall},
};

pub(crate) use super::master_lag::{DIAGNOSIS_KEY, diagnose_release, parked as parked_master_lag};
pub use super::master_lag::{
    MASTER_LAG_SECONDS, MASTER_LAG_SUBJECT, TOLD_KEY, held_open_landing, holds_open, master_lag,
};
pub(super) use super::master_lag::{
    close_held_open_caught_up, master_lagging, oldest_unverified_landing,
};
pub use ignite_core::protocol::tickets::JUSTICIAR_LABEL as LABEL;

/// The prefix of subjects identifying regression tickets whose handling has stalled.
pub(super) const REGRESSION_STALL_SUBJECT: &str = "regression-stall:";

/// The model tier a justiciar ticket asks for.
const TIER: &str = "tier:high";

/// The label of a ticket that only a person can work, which dispatch offers to no worker.
const NEEDS_PERSON: &str = "needs:person";

/// How often a metadata write is tried when other writes keep coming between its read and write.
const ATTEMPTS: usize = 8;

/// The subject of the signature [`released_repeatedly`] files under, followed by the ticket.
/// Closing that justiciar ticket forgets the ticket's releases (see `releases`).
pub use ignite_store::hub::releases::RELEASED_SUBJECT;

/// The ticket fields of a justiciar ticket.
pub(super) fn fields(title: String, body: String) -> TicketFields {
    let all = vec![LABEL.to_owned(), TIER.to_owned()];
    TicketFields {
        title: Some(title),
        body: Some(body),
        ticket_type: Some(TicketType::Task),
        priority: Some(0),
        labels: Some(all),
        ..TicketFields::default()
    }
}

/// How long a new `loop:` justiciar ticket waits before a worker may claim it, so a loop that
/// recovers on its next round after a transient outage closes before starting a session.
pub const LOOP_SETTLE_SECONDS: f64 = 120.0;

/// Files or comments on the justiciar ticket for `report`.
pub fn report(
    conn: &mut Connection,
    author: Author,
    report: &JusticiarReport,
    now: Timestamp,
) -> Result<Filed> {
    // The ticket is pinned to the machine that reported it (see `filing`), and falls back to
    // another machine when that one goes silent, since it is filed released. A report for a
    // person is pinned to no machine, but its subject still names the machine, so each machine
    // keeps its own ticket and its own recovery closes it.
    let subject = if report.on_machine {
        format!("{}@{}", report.subject, report.machine)
    } else {
        report.subject.clone()
    };
    let mut fields = if report.person {
        person_fields(report)
    } else {
        let body = format!(
            "Reported by {} ({}).\n\n{}\n\nRead `ignite guide justiciar` before anything else.",
            report.host, report.machine, report.details
        );
        fields(report.title.clone(), body)
    };
    if report.on_machine && !report.person {
        fields
            .labels
            .get_or_insert_with(Vec::new)
            .push(machine_label(&report.host));
    }
    if report.subject.starts_with("loop:") {
        let until = now.plus_seconds(LOOP_SETTLE_SECONDS);
        fields.defer_until = Some(Some(until));
        fields
            .metadata
            .get_or_insert_with(BTreeMap::new)
            .insert(SETTLE_UNTIL_KEY.to_owned(), Value::from(until.to_string()));
    }
    let filing = Filing {
        signature: Signature::of_subject(&subject, LABEL),
        evidence: report.evidence.clone(),
        fields,
        deps: Vec::new(),
        released: true,
        person: report.person,
    };
    if report.subject.starts_with("request:") {
        filing::file_or(conn, author, &filing, now, |conn| {
            let mentioned = mentioned_tickets(conn, &report.title, &report.details)?;
            open_justiciar_for(conn, &mentioned)
        })
    } else {
        filing::file(conn, author, &filing, now)
    }
}

/// The ticket fields of a report that only a person can act on, such as a machine's expired
/// CLI login: a P0 ticket labelled `needs:person`, which no worker is offered and the dashboard
/// lists under "Needs a person". It keeps the justiciar signature (see [`report`]), so the
/// daemon's recovery closes it as it would a justiciar ticket.
fn person_fields(report: &JusticiarReport) -> TicketFields {
    TicketFields {
        title: Some(report.title.clone()),
        body: Some(format!(
            "Reported by {} ({}).\n\n{}",
            report.host, report.machine, report.details
        )),
        ticket_type: Some(TicketType::Task),
        priority: Some(0),
        labels: Some(vec![NEEDS_PERSON.to_owned()]),
        ..TicketFields::default()
    }
}

/// Which machine-scoped reports have a corresponding daemon recovery observation.
pub(super) fn watches(subject: &str) -> bool {
    subject.starts_with("loop:")
        || subject.starts_with("idle:")
        || subject.starts_with("release-selftest:")
        || subject == "crash:startup:"
        || subject.starts_with(CLI_HOLD_PREFIX)
}

/// The start of the subject of a daemon's report that an app's CLI turns fail on its machine.
const CLI_HOLD_PREFIX: &str = "cli-hold:";

const RECOVERED_SIGHTING_KEY: &str = "ignite_justiciar_recovered_sighting";

pub(super) fn latest_sighting(ticket: &Ticket) -> Option<String> {
    filing::strings(&ticket.metadata, SIGHTINGS_KEY).pop()
}

/// Records the latest sighting as recovered if the authenticated machine's evidence covers it.
/// Normal upkeep still decides when to comment and when to close.
pub fn cleared(
    conn: &mut Connection,
    machine: &MachineId,
    report: &JusticiarCleared,
    now: Timestamp,
) -> Result<()> {
    if !watches(&report.subject) {
        return Ok(());
    }
    let signature = Signature::of_subject(&format!("{}@{machine}", report.subject), LABEL);
    for _ in 0..ATTEMPTS {
        let Some(id) = filing::open_ticket(conn, &signature)? else {
            return Ok(());
        };
        let Some(ticket) =
            tickets::load(conn, &id)?.filter(|ticket| ticket.status != Status::Closed)
        else {
            continue;
        };
        let Some(latest) = latest_sighting(&ticket) else {
            return Ok(());
        };
        let covered = match &report.recovery {
            JusticiarRecovery::LoopRound { finished_at } if report.subject.starts_with("loop:") => {
                // New sightings carry the daemon's observation time, so both times are on
                // the same clock. Older daemons recorded only their loop registration time.
                let observed_at = latest
                    .split_once('|')
                    .and_then(|(at, _)| Timestamp::parse(at).ok())
                    .unwrap_or_else(|| sighted_at(&ticket));
                *finished_at > observed_at
            }
            JusticiarRecovery::Sighting { evidence } if !report.subject.starts_with("loop:") => {
                *evidence == latest
            }
            _ => false,
        };
        let recovered = Value::from(latest);
        if !covered || ticket.metadata.get(RECOVERED_SIGHTING_KEY) == Some(&recovered) {
            return Ok(());
        }
        let set = BTreeMap::from([(RECOVERED_SIGHTING_KEY, recovered)]);
        let operation = clearing::meta(&id, set, &[]);
        if clearing::apply(conn, &ticket, vec![operation], now)? {
            // The hold's app may claim the ticket before the next upkeep pass closes it.
            if report.subject.starts_with(CLI_HOLD_PREFIX) {
                clearing::settle_one(conn, &id, now)?;
            }
            return Ok(());
        }
    }
    Err(StoreError::Invalid(format!(
        "clearing {} on {machine} did not commit after {ATTEMPTS} attempts",
        report.subject
    )))
}

/// The latest sighting is the only one that can clear the ticket. If the fault is reported
/// again, its new sighting supersedes the stored recovery.
pub(super) fn daemon_verdict(subject: &str, machine: &str, ticket: &Ticket) -> Verdict {
    let recovered = ticket
        .metadata
        .get(RECOVERED_SIGHTING_KEY)
        .and_then(Value::as_str);
    if recovered.is_none() || recovered != latest_sighting(ticket).as_deref() {
        return Verdict::Present;
    }
    // A passing probe ended the hold and let its parked slots run, so nothing is left to wait
    // for. If the hold returns, its new report reopens the ticket.
    if subject.starts_with(CLI_HOLD_PREFIX) {
        return Verdict::ConfirmedClear(format!(
            "daemon {machine} ran a probe turn that passed and ended the CLI hold."
        ));
    }
    let reason = if subject.starts_with("release-selftest:") || subject == "crash:startup:" {
        format!("daemon {machine} recorded three clean starts on newer releases.")
    } else {
        format!("daemon {machine} reported a successful round of `{subject}`.")
    };
    Verdict::Cleared(reason)
}

/// Files a machine resource stall or adds the latest sighting to its open ticket.
pub(super) fn file_resource_stall(
    conn: &mut Connection,
    subject: &str,
    evidence: String,
    title: String,
    body: String,
    now: Timestamp,
) -> Result<Filed> {
    let filing = Filing {
        signature: Signature::of_subject(subject, LABEL),
        evidence,
        fields: fields(title, body),
        deps: Vec::new(),
        released: true,
        person: false,
    };
    filing::file(conn, UPKEEP, &filing, now)
}

/// Whether a regression-stall ticket for the same regression and stall reason was closed by a
/// worker less than [`MASTER_LAG_SECONDS`] before `now`. A justiciar that confirms the holder
/// is making progress (for example on an `Old` regression delayed by an unrelated outage) closes
/// the escalation without closing the regression. Skipping the same stall reason during the
/// grace window avoids an immediate re-filing loop, while a different stall reason (such as
/// `Inactive`, `Unclaimed` or `HolderUnavailable`) still escalates at once.
fn recently_closed_regression_stall(
    conn: &Connection,
    signature: &Signature,
    reason: &str,
    now: Timestamp,
) -> Result<bool> {
    let newest: Option<(String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT status, closed_at, metadata FROM tickets
             WHERE json_extract(metadata, '$.ignite_signature') = ?1
             ORDER BY created_at DESC, id DESC LIMIT 1",
            [signature.key()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((status, Some(closed_at), metadata)) = newest else {
        return Ok(false);
    };
    if status != "closed" || now.seconds_since(parse_time(&closed_at)?) >= MASTER_LAG_SECONDS {
        return Ok(false);
    }
    let metadata: BTreeMap<String, Value> = match metadata {
        Some(json) => serde_json::from_str(&json)
            .map_err(|error| StoreError::Invalid(format!("regression-stall metadata: {error}")))?,
        None => BTreeMap::new(),
    };
    if metadata.contains_key(filing::AUTO_CLOSED_KEY) {
        return Ok(false);
    }
    Ok(filing::strings(&metadata, filing::SIGHTINGS_KEY)
        .iter()
        .any(|seen| seen == reason))
}

pub(super) fn file_regression_stall(
    conn: &mut Connection,
    regression: &str,
    stall: &Stall,
    now: Timestamp,
) -> Result<Option<Filed>> {
    let reason = stall.reason();
    let signature =
        Signature::of_subject(&format!("{REGRESSION_STALL_SUBJECT}{regression}"), LABEL);
    if recently_closed_regression_stall(conn, &signature, &reason, now)? {
        return Ok(None);
    }
    let body = format!(
        "Regression ticket {regression} is holding back `master`. {reason}\n\n\
         Read `ignite guide justiciar`, then check the regression's history, the worker if one \
         holds it, and the tip verification results."
    );
    let filing = Filing {
        signature,
        evidence: reason,
        fields: fields(format!("Handling of regression {regression} stalled"), body),
        deps: Vec::new(),
        released: true,
        person: false,
    };
    Ok(Some(filing::file(conn, UPKEEP, &filing, now)?))
}

/// Whether a regression-stall escalation should yield a machine's only repair slot.
pub(crate) fn yields_to_repair(
    conn: &Connection,
    escalation: &str,
    now: Timestamp,
    admissible: impl FnOnce(&str) -> bool,
) -> Result<bool> {
    let subject: Option<String> = conn
        .prepare_cached(
            "SELECT metadata -> ?2 ->> 'subject' FROM tickets
             WHERE id = ?1 AND metadata -> ?2 ->> 'category' = ?3",
        )?
        .query_row((escalation, FAULT_KEY, LABEL), |row| row.get(0))
        .optional()?
        .flatten();
    let Some(regression) = subject
        .as_deref()
        .and_then(|subject| subject.strip_prefix(REGRESSION_STALL_SUBJECT))
        .filter(|regression| admissible(regression))
    else {
        return Ok(false);
    };
    // The current stall may differ from the one that first filed this escalation.
    regression_stalls::can_prioritize_repair(conn, regression, now)
}

/// Files the justiciar ticket for `ticket`, which different sessions released and which the hub
/// no longer offers, or comments on the open one. The session of each release is a sighting, so
/// a release by a session the ticket has not yet heard from adds a comment, and a session
/// releasing again adds nothing.
pub fn released_repeatedly(
    conn: &mut Connection,
    ticket: &str,
    title: &str,
    releases: &Releases,
    now: Timestamp,
) -> Result<Option<Filed>> {
    let mut notes = String::new();
    for release in &releases.releases {
        let _ = write!(
            notes,
            "Released by {} at {} ({}):\n\n",
            release.session, release.at, release.cause
        );
        for line in release.note.lines() {
            let _ = writeln!(notes, "> {line}");
        }
        notes.push('\n');
    }
    let body = format!(
        "Ticket {ticket} (\"{title}\") was released {} times by {} different sessions, so the \
         pool is no longer offered it: each worker met an obstacle that the next would meet \
         too.\n\n{notes}Read `ignite guide justiciar`, then fix the ticket so that a worker can \
         complete it: rewrite its acceptance, split it into tickets that can each be done, remove \
         a dependency it cannot have, or label it `needs:person` with an interim path. Changing \
         its body or acceptance, `ignite ticket update {ticket} --release`, or closing this \
         ticket lets the pool take it again.",
        releases.releases.len(),
        releases.sessions().len(),
    );
    let evidence = releases
        .releases
        .last()
        .map(|release| release.session.clone())
        .unwrap_or_default();
    let filing = Filing {
        signature: Signature::of_subject(&format!("{RELEASED_SUBJECT}:{ticket}"), LABEL),
        evidence,
        fields: fields(format!("{ticket} was released repeatedly: {title}"), body),
        deps: Vec::new(),
        released: true,
        person: false,
    };
    // Verification can finish after a release commits, before the justiciar filing.
    filing::file_if_or(
        conn,
        UPKEEP,
        &filing,
        now,
        |conn| open_justiciar_for(conn, &[ticket.to_owned()]),
        |tx| {
            let Some(ticket) = tickets::load(tx, ticket)? else {
                return Ok(false);
            };
            Ok(ticket.status != Status::Closed
                && super::regressions::passing(tx, &ticket)?.is_none())
        },
    )
}

/// An open justiciar ticket whose title or body names any of `subject_tickets`.
fn open_justiciar_for(
    conn: &Connection,
    subject_tickets: &[String],
) -> Result<Option<super::filing::Match>> {
    if subject_tickets.is_empty() {
        return Ok(None);
    }
    let open = filing::open_with_label(conn, LABEL)?;
    Ok(open
        .into_iter()
        .find(|(_, title, body)| {
            subject_tickets
                .iter()
                .any(|id| contains_ticket_id(title, id) || contains_ticket_id(body, id))
        })
        .map(|(matched, _, _)| matched))
}

/// Ticket IDs named in `title` or `details` that exist in the `tickets` table.
fn mentioned_tickets(conn: &Connection, title: &str, details: &str) -> Result<Vec<String>> {
    let mut candidates = Vec::new();
    for text in [title, details] {
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_alphanumeric() {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'-')
                {
                    i += 1;
                }
                let token = text[start..i].trim_end_matches(['.', '-']);
                if TicketId::new(token).is_ok() && !candidates.iter().any(|c| c == token) {
                    candidates.push(token.to_owned());
                }
            } else {
                i += 1;
            }
        }
    }
    let mut found = Vec::new();
    let mut stmt = conn.prepare_cached("SELECT 1 FROM tickets WHERE id = ?1")?;
    for candidate in candidates {
        if stmt.exists([&candidate])? {
            found.push(candidate);
        }
    }
    Ok(found)
}

fn contains_ticket_id(text: &str, ticket_id: &str) -> bool {
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(offset) = text[start..].find(ticket_id) {
        let idx = start + offset;
        let end = idx + ticket_id.len();
        let left_ok = idx == 0 || (!is_id_char(bytes[idx - 1]) && bytes[idx - 1] != b'.');
        let right_ok = end == bytes.len()
            || !(is_id_char(bytes[end])
                || (bytes[end] == b'.'
                    && bytes.get(end + 1).is_some_and(|&byte| is_id_char(byte))));
        if left_ok && right_ok {
            return true;
        }
        start = end;
    }
    false
}

fn is_id_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}
