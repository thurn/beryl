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

use ignite_core::ids::MachineId;
use ignite_core::pins::machine_label;
use ignite_core::protocol::hub::{JusticiarCleared, JusticiarRecovery, JusticiarReport};
use ignite_core::protocol::tickets::{
    BatchRequest, Operation, Precondition, Status, Ticket, TicketFields, TicketType,
};
use ignite_core::time::Timestamp;
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::hub::feed;
use ignite_store::hub::releases::Releases;
use ignite_store::hub::{tickets, tips};
use ignite_store::{Result, StoreError};

use super::clearing;
use super::clearing_kinds::{Verdict, sighted_at};
use super::filing::{
    self, Author, Change, FAULT_KEY, Filed, Filing, SETTLE_UNTIL_KEY, SIGHTINGS_KEY, UPKEEP,
};
use super::signature::Signature;
use super::{
    parse_time,
    regression_stalls::{self, Stall},
};

pub use ignite_core::protocol::tickets::JUSTICIAR_LABEL as LABEL;

/// The subject of the signature [`master_lag`] files under.
pub const MASTER_LAG_SUBJECT: &str = "master-lag";

/// The prefix of subjects identifying regression tickets whose handling has stalled.
pub(super) const REGRESSION_STALL_SUBJECT: &str = "regression-stall:";

/// The model tier a justiciar ticket asks for.
const TIER: &str = "tier:high";

/// How long the oldest landing on `staging` that `master` does not hold may wait before a
/// justiciar ticket is filed: two hours. A tip round under load takes a few minutes, and a
/// failing check already has a regression ticket, so two hours without `master` moving is a
/// fault that no other ticket covers. At 30 minutes, most tickets filed were closed as "no
/// emergency" by a worker who found ordinary regressions holding `master` back.
pub const MASTER_LAG_SECONDS: f64 = 2.0 * 3600.0;

/// Landings older than this are left out of the lag check, so history imported from before
/// the hub existed never counts as lag.
const LAG_HORIZON_SECONDS: f64 = 7.0 * 86_400.0;

/// The subject of the signature [`released_repeatedly`] files under, followed by the ticket.
/// Closing that justiciar ticket forgets the ticket's releases (see `releases`).
pub use ignite_store::hub::releases::RELEASED_SUBJECT;

/// The ticket fields of a justiciar ticket.
fn fields(title: String, body: String) -> TicketFields {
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
    // another machine when that one goes silent, since it is filed released.
    let subject = if report.on_machine {
        format!("{}@{}", report.subject, report.machine)
    } else {
        report.subject.clone()
    };
    let body = format!(
        "Reported by {} ({}).\n\n{}\n\nRead `ignite guide justiciar` before anything else.",
        report.host, report.machine, report.details
    );
    let mut fields = fields(report.title.clone(), body);
    if report.on_machine {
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
    };
    filing::file(conn, author, &filing, now)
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

fn latest_sighting(ticket: &Ticket) -> Option<String> {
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
    };
    filing::file(conn, UPKEEP, &filing, now)
}

/// The oldest landing in the last week that came after the last verified tip, as its landing
/// time and ticket, if there is one.
pub(super) fn oldest_unverified_landing(
    conn: &Connection,
    now: Timestamp,
) -> Result<Option<(Timestamp, String)>> {
    let last_verified: Option<String> = conn
        .query_row(
            "SELECT max(verified) FROM tips WHERE state = 'verified' AND verified IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let horizon = now.plus_seconds(-LAG_HORIZON_SECONDS);
    let after = match &last_verified {
        Some(text) => {
            let verified = parse_time(text)?;
            if verified > horizon {
                verified
            } else {
                horizon
            }
        }
        None => horizon,
    };
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT landed_at, id FROM tickets
             WHERE landed_at IS NOT NULL AND landed_at > ?1
             ORDER BY landed_at LIMIT 1",
            [after.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    row.map(|(at, id)| Ok((parse_time(&at)?, id))).transpose()
}

/// Whether a landing has waited [`MASTER_LAG_SECONDS`] or more for `master` at `now`.
pub(super) fn master_lagging(conn: &Connection, now: Timestamp) -> Result<bool> {
    Ok(oldest_unverified_landing(conn, now)?
        .is_some_and(|(landed_at, _)| now.seconds_since(landed_at) >= MASTER_LAG_SECONDS))
}

/// The ticket metadata key that lists the stuck landings a regression ticket was told about.
pub const TOLD_KEY: &str = "ignite_master_lag_told";

/// The metadata key whose new comment number the holding machine's daemon delivers to the
/// session working the ticket, as `ignite tell` sets it.
const TELL_KEY: &str = "tell";

/// How often a tell is tried when other writes keep coming between its read and its write.
const ATTEMPTS: usize = 8;

/// Tells each regression ticket in `tickets` that `master` has waited for the stuck landing
/// `landing`, once per landing: a comment, with [`TELL_KEY`] set to its number so the session
/// working the ticket gets it as a message. A ticket nobody holds keeps the comment for
/// whoever starts it. Upkeep's own comments do not stop a ticket from closing once its fault
/// clears (see `super::clearing`).
fn tell_regressions(
    conn: &mut Connection,
    tickets: &[String],
    landing: &str,
    text: &str,
    now: Timestamp,
) -> Result<Vec<Filed>> {
    let mut told = Vec::new();
    for ticket in tickets {
        told.push(tell_one(conn, ticket, landing, text, now)?);
    }
    Ok(told)
}

fn tell_one(
    conn: &mut Connection,
    ticket: &str,
    landing: &str,
    text: &str,
    now: Timestamp,
) -> Result<Filed> {
    for _ in 0..ATTEMPTS {
        let seq = feed::current(conn)?;
        let (metadata, last): (Option<String>, i64) = conn.query_row(
            "SELECT t.metadata, (SELECT coalesce(max(n), 0) FROM comments c WHERE c.ticket = t.id)
             FROM tickets t WHERE t.id = ?1",
            [ticket],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let metadata: BTreeMap<String, Value> = match metadata {
            Some(json) => serde_json::from_str(&json)
                .map_err(|error| StoreError::Invalid(format!("metadata of {ticket}: {error}")))?,
            None => BTreeMap::new(),
        };
        let mut landings = filing::strings(&metadata, TOLD_KEY);
        if landings.iter().any(|seen| seen == landing) {
            return Ok(Filed {
                ticket: ticket.to_owned(),
                change: Change::Unchanged,
            });
        }
        landings.push(landing.to_owned());
        let request = BatchRequest {
            preconditions: vec![Precondition::Seq { seq }],
            ops: vec![
                Operation::Comment {
                    id: ticket.to_owned(),
                    text: text.to_owned(),
                },
                Operation::Update {
                    id: ticket.to_owned(),
                    set: None,
                    add_labels: Vec::new(),
                    remove_labels: Vec::new(),
                    set_meta: BTreeMap::from([
                        (TELL_KEY.to_owned(), Value::from(last + 1)),
                        (TOLD_KEY.to_owned(), Value::from(landings)),
                    ]),
                    unset_meta: Vec::new(),
                },
            ],
        };
        if let BatchOutcome::Applied(_) =
            batch::apply(conn, &request, UPKEEP.actor, UPKEEP.machine, now)?
        {
            return Ok(Filed {
                ticket: ticket.to_owned(),
                change: Change::Commented,
            });
        }
    }
    Err(StoreError::Invalid(format!(
        "telling {ticket} about master lag did not commit after {ATTEMPTS} attempts"
    )))
}

/// Whether a master-lag ticket that reported the stuck landing `landing` was closed less than
/// [`MASTER_LAG_SECONDS`] before `now` and no tip seen at or after its fix has failed yet. Its
/// worker either found nothing for Ignite to fix or landed a fix that has not yet had time to
/// move `master`, so a new ticket for the same landing would send a second worker after the same
/// stall. Once a tip seen at or after `landed_at` (or `closed_at` when nothing landed) fails, or
/// the stall outlasts that wait, a new ticket is filed.
fn recently_closed_for(conn: &Connection, landing: &str, now: Timestamp) -> Result<bool> {
    let key = Signature::of_subject(MASTER_LAG_SUBJECT, LABEL).key();
    let newest: Option<(Option<String>, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT closed_at, landed_at, metadata FROM tickets
             WHERE json_extract(metadata, '$.ignite_signature') = ?1 AND status = 'closed'
             ORDER BY created_at DESC, id DESC LIMIT 1",
            [key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((Some(closed_at), landed_at, metadata)) = newest else {
        return Ok(false);
    };
    if now.seconds_since(parse_time(&closed_at)?) >= MASTER_LAG_SECONDS {
        return Ok(false);
    }
    let since = landed_at.as_deref().unwrap_or(&closed_at);
    let failed_after: Option<()> = conn
        .query_row(
            "SELECT 1 FROM tips WHERE state = 'failed' AND seen >= ?1 LIMIT 1",
            [since],
            |_| Ok(()),
        )
        .optional()?;
    if failed_after.is_some() {
        return Ok(false);
    }
    let metadata: BTreeMap<String, Value> = match metadata {
        Some(json) => serde_json::from_str(&json)
            .map_err(|error| StoreError::Invalid(format!("master-lag metadata: {error}")))?,
        None => BTreeMap::new(),
    };
    Ok(filing::strings(&metadata, filing::SIGHTINGS_KEY)
        .iter()
        .any(|seen| seen.lines().next() == Some(landing)))
}

/// Maximum total lag during which an actively progressing tip round delays a `master-lag` alert:
/// four hours (still well before the six-hour landings freeze), bounding repeated restarts that
/// never promote `master`.
const PROGRESSING_LAG_CAP_SECONDS: f64 = 2.0 * MASTER_LAG_SECONDS;

/// Maximum age of a candidate with observed check failures before `master_lag` stops waiting for
/// its round to record a verdict and file a regression ticket: one hour.
const CANDIDATE_FAILURE_GRACE_SECONDS: f64 = 3600.0;

/// Whether a regression closed or had a failing check switched off less than
/// [`MASTER_LAG_SECONDS`] before `now` during this lag episode, and no tip seen at or after that
/// unblock has failed yet.
///
/// A regression ticket can close with a landed fix or without one (when another landing already
/// fixed the check, or a culprit revert removed the bad commit), and upkeep can switch off an
/// unproven check immediately after filing its regression. Each unblocks `master`, but the next
/// tip verification round still needs time to run and promote `master`. Once a tip seen at or
/// after the unblock fails, or [`MASTER_LAG_SECONDS`] elapses, the wait ends.
fn regression_fix_awaiting_verification(
    conn: &Connection,
    lag_since: Timestamp,
    now: Timestamp,
) -> Result<bool> {
    let since_text = lag_since.to_string();
    let mut failed_after =
        conn.prepare_cached("SELECT 1 FROM tips WHERE state = 'failed' AND seen >= ?1 LIMIT 1")?;
    let mut closed_regressions = conn.prepare_cached(
        "SELECT DISTINCT coalesce(t.landed_at, t.closed_at), t.closed_at
         FROM regressions r JOIN tickets t ON t.id = r.ticket
         WHERE t.status = 'closed' AND t.closed_at IS NOT NULL AND t.closed_at >= ?1",
    )?;
    for row in closed_regressions.query_map([&since_text], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })? {
        let (unblocked_at, closed_at) = row?;
        if now.seconds_since(parse_time(&closed_at)?) < MASTER_LAG_SECONDS
            && failed_after
                .query_row([&unblocked_at], |_| Ok(()))
                .optional()?
                .is_none()
        {
            return Ok(true);
        }
    }
    let mut switched_off = conn.prepare_cached(
        "SELECT DISTINCT at FROM check_state_changes
         WHERE state = 'off' AND previous = 'on' AND at >= ?1
           AND (ticket IS NOT NULL OR check_name IN (SELECT check_name FROM regressions))",
    )?;
    for row in switched_off.query_map([&since_text], |row| row.get::<_, String>(0))? {
        let switched_at = row?;
        if now.seconds_since(parse_time(&switched_at)?) < MASTER_LAG_SECONDS
            && failed_after
                .query_row([&switched_at], |_| Ok(()))
                .optional()?
                .is_none()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether an online, active machine is making progress on the selected tip candidate, so the
/// round should be allowed to finish and either promote `master` or file its regression ticket.
fn tip_round_progressing(conn: &Connection, waited: f64, now: Timestamp) -> Result<bool> {
    if waited >= PROGRESSING_LAG_CAP_SECONDS {
        return Ok(false);
    }
    let Some(tip) = tips::candidate(conn)? else {
        return Ok(false);
    };
    let row: Option<(String, String, bool, bool)> = conn
        .query_row(
            "SELECT state, seen, observed_failures IS NOT NULL, failure IS NOT NULL
             FROM tips WHERE commit_sha = ?1",
            [tip.commit.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((state, seen, has_observed_failures, has_failure)) = row else {
        return Ok(false);
    };
    if !matches!(state.as_str(), "seen" | "verifying") || has_failure {
        return Ok(false);
    }
    if has_observed_failures
        && now.seconds_since(parse_time(&seen)?) >= CANDIDATE_FAILURE_GRACE_SECONDS
    {
        return Ok(false);
    }
    super::freeze::candidate_has_active_round(conn, &tip.commit, now)
}

fn tip_failure_note(conn: &Connection, landed_at: Timestamp) -> Result<String> {
    let (report, context) = if let Some(report) = tips::candidate_failures(conn)? {
        (report, "Required checks reported failures at candidate")
    } else if let Some((report, completed)) = tips::latest_failure(conn, landed_at)? {
        let context = if completed {
            "A completed round recorded failures at"
        } else {
            "Required checks reported failures at earlier candidate"
        };
        (report, context)
    } else {
        return Ok(String::new());
    };
    let mut note = format!("{context} `{}`.\n\n", report.commit);
    for key in report.checks.iter().take(10) {
        let platform = key.platform.map_or("portable", |os| os.as_str());
        let _ = writeln!(note, "- `{}` ({platform})", key.check);
    }
    if report.checks.len() > 10 {
        let _ = writeln!(note, "- {} more", report.checks.len() - 10);
    }
    note.push_str("\nAny later candidate needs results for its own check inputs.\n\n");
    Ok(note)
}

/// Files a justiciar ticket when a landing has waited [`MASTER_LAG_SECONDS`] for `master`.
/// When open regression tickets explain the stall, it tells the ones making progress and
/// escalates the ones that stalled. A recently closed master-lag ticket, or a regression
/// ticket closed with a landed fix, gives its fix time to reach the verified branch.
pub fn master_lag(conn: &mut Connection, now: Timestamp) -> Result<Vec<Filed>> {
    let Some((landed_at, ticket)) = oldest_unverified_landing(conn, now)? else {
        return Ok(Vec::new());
    };
    let waited = now.seconds_since(landed_at);
    if waited < MASTER_LAG_SECONDS {
        return Ok(Vec::new());
    }
    let minutes = waited / 60.0;
    let regressions = regression_stalls::open(conn, now)?;
    if !regressions.is_empty() {
        let mut filed = Vec::new();
        let mut progressing = Vec::new();
        for (regression, stall) in regressions {
            if let Some(stall) = stall {
                if let Some(entry) = file_regression_stall(conn, &regression, &stall, now)? {
                    filed.push(entry);
                }
            } else {
                progressing.push(regression);
            }
        }
        let text = format!(
            "`master` has not moved for {minutes:.0} minutes: ticket {ticket} landed on \
             `staging` at {landed_at} and no tip since has been verified. This regression \
             ticket is still making progress. Fixing its failing checks will help move `master`."
        );
        filed.extend(tell_regressions(conn, &progressing, &ticket, &text, now)?);
        return Ok(filed);
    }
    if super::freeze::covers_master_lag(conn, now)?
        || recently_closed_for(conn, &ticket, now)?
        || regression_fix_awaiting_verification(conn, landed_at, now)?
        || tip_round_progressing(conn, waited, now)?
    {
        return Ok(Vec::new());
    }
    let failures = tip_failure_note(conn, landed_at)?;
    let after_close = closed_with_landing(conn, &ticket)?;
    let body = format!(
        "`master` has not moved for {minutes:.0} minutes: ticket {ticket} landed at {landed_at} \
         and no tip since has been verified. Tip verification is the only thing that moves \
         `master`, so nothing reaches it, and no fix to Ignite is released from it, until \
         this is fixed.\n\n{failures}Look at the tip loop's state in `ignite status` and the daemon \
         log on each machine, the open regression and fleet tickets, and the dashboard's \
         tips page. Read `ignite guide justiciar` before anything else."
    );
    let filing = Filing {
        signature: Signature::of_subject(MASTER_LAG_SUBJECT, LABEL),
        // New check evidence goes on the existing ticket for this landing. The first line is
        // always the landing, which `recently_closed_for` reads.
        evidence: [Some(ticket), (!failures.is_empty()).then_some(failures)]
            .into_iter()
            .chain([after_close.map(|at| format!("after the close at {at}"))])
            .flatten()
            .collect::<Vec<_>>()
            .join("\n"),
        fields: fields(
            format!("master has not moved for {minutes:.0} minutes"),
            body,
        ),
        deps: Vec::new(),
        released: true,
    };
    Ok(vec![filing::file(conn, UPKEEP, &filing, now)?])
}

/// When the newest master-lag ticket was closed by a person or worker while it held a sighting
/// of `landing`. `filing::file` never files a sighting that a closed ticket already holds, but
/// once [`recently_closed_for`]'s grace window has passed, or a tip after the fix has failed,
/// the same stuck landing is news: the close did not move `master`. Naming the close in the
/// evidence makes the report a new sighting, which reopens that ticket. Each close allows one
/// such report, so the alert cannot loop faster than the grace window.
fn closed_with_landing(conn: &Connection, landing: &str) -> Result<Option<String>> {
    let key = Signature::of_subject(MASTER_LAG_SUBJECT, LABEL).key();
    let newest: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT closed_at, metadata FROM tickets
             WHERE json_extract(metadata, '$.ignite_signature') = ?1 AND status = 'closed'
               AND NOT EXISTS (SELECT 1 FROM tickets newer
                 WHERE json_extract(newer.metadata, '$.ignite_signature') = ?1
                   AND newer.status != 'closed')
             ORDER BY created_at DESC, id DESC LIMIT 1",
            [key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((Some(closed_at), metadata)) = newest else {
        return Ok(None);
    };
    let metadata: BTreeMap<String, Value> = match metadata {
        Some(json) => serde_json::from_str(&json)
            .map_err(|error| StoreError::Invalid(format!("master-lag metadata: {error}")))?,
        None => BTreeMap::new(),
    };
    let held = filing::strings(&metadata, SIGHTINGS_KEY)
        .iter()
        .any(|seen| seen.lines().next() == Some(landing));
    Ok((held && !metadata.contains_key(filing::AUTO_CLOSED_KEY)).then_some(closed_at))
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

fn file_regression_stall(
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
    };
    // Verification can finish after a release commits, before the justiciar filing.
    filing::file_if(conn, UPKEEP, &filing, now, |tx| {
        let Some(ticket) = tickets::load(tx, ticket)? else {
            return Ok(false);
        };
        Ok(ticket.status != Status::Closed && super::regressions::passing(tx, &ticket)?.is_none())
    })
}
