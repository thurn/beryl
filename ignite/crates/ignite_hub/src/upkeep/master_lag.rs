//! Master-lag justiciar alerts: when `master` has not moved for [`MASTER_LAG_SECONDS`] although
//! commits landed on `staging`.
//!
//! Tip verification is the only thing that moves `master`, so when it is stuck, nothing reaches
//! `master` and no fix to Ignite itself is released from it. While lag is below
//! [`REGRESSION_EXPLAINS_SECONDS`] (four hours), open regression tickets explain the stall:
//! upkeep tells the ones making progress how long `master` has waited and escalates the ones that
//! stalled. Once lag reaches four hours, upkeep files or reopens the master-lag justiciar ticket
//! even when regression tickets are open or a fix is awaiting verification, listing the chain of
//! failed tips and their regression tickets so the worker sees the rate of new breakage.
//!
//! Landing under an open master-lag ticket releases it instead of closing it while `master` still
//! lacks the landing it names ([`holds_open`]), and upkeep closes it once `master` catches up
//! ([`close_held_open_caught_up`]).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use ignite_core::ids::Commit;
use ignite_core::protocol::hub::ResultKey;
use ignite_core::protocol::tickets::{BatchRequest, Operation, Precondition, Status, Ticket};
use ignite_core::time::Timestamp;
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::hub::feed;
use ignite_store::hub::{tickets, tips};
use ignite_store::{Result, StoreError};

use super::filing::{self, Change, Filed, Filing, SIGHTINGS_KEY, UPKEEP};
use super::justiciar::{self, LABEL};
use super::regression_stalls::Stall;
use super::signature::Signature;
use super::{parse_time, regression_stalls};

#[path = "master_lag_wait.rs"]
mod wait;
pub(crate) use wait::{DIAGNOSIS_KEY, diagnose_release, parked};

/// The subject of the signature [`master_lag`] files under.
pub const MASTER_LAG_SUBJECT: &str = "master-lag";

/// How long the oldest landing on `staging` that `master` does not hold may wait before a
/// justiciar ticket is filed: two hours. A tip round under load takes a few minutes, and a
/// failing check already has a regression ticket, so two hours without `master` moving is a
/// fault that no other ticket covers. At 30 minutes, most tickets filed were closed as "no
/// emergency" by a worker who found ordinary regressions holding `master` back.
pub const MASTER_LAG_SECONDS: f64 = 2.0 * 3600.0;

/// Landings older than this are left out of the lag check, so history imported from before
/// the hub existed never counts as lag.
const LAG_HORIZON_SECONDS: f64 = 7.0 * 86_400.0;

/// The ticket metadata key that lists the stuck landings a regression ticket was told about.
pub const TOLD_KEY: &str = "ignite_master_lag_told";

/// The metadata key whose new comment number the holding machine's daemon delivers to the
/// session working the ticket, as `ignite tell` sets it.
const TELL_KEY: &str = "tell";

/// How often a tell is tried when other writes keep coming between its read and its write.
const ATTEMPTS: usize = 8;

/// Maximum total lag during which an actively progressing tip round delays a `master-lag` alert:
/// four hours (still well before the six-hour landings freeze), bounding repeated restarts that
/// never promote `master`.
const PROGRESSING_LAG_CAP_SECONDS: f64 = 2.0 * MASTER_LAG_SECONDS;

/// How long open regression tickets and regression fixes awaiting verification may stand in for
/// a master-lag ticket: four hours, as long as a progressing round may.
///
/// Each regression explains only its own failing tip. On 2026-12-09 seven tips failed in a row,
/// each with a new check, and a regression closed or a check was switched off at least every two
/// hours, so [`regression_fix_awaiting_verification`] kept restarting its two-hour wait and no
/// master-lag ticket was filed until the landings freeze at six hours. Past this bound the stall
/// as a whole needs a worker, however well each regression is handled.
const REGRESSION_EXPLAINS_SECONDS: f64 = PROGRESSING_LAG_CAP_SECONDS;

/// Maximum age of a candidate with observed check failures before `master_lag` stops waiting for
/// its round to record a verdict and file a regression ticket: one hour.
const CANDIDATE_FAILURE_GRACE_SECONDS: f64 = 3600.0;

/// Maximum failed tips listed in the chain summary of a four-hour stall.
const MAX_CHAIN_TIPS: usize = 20;

/// Maximum failing checks listed per tip in the chain summary.
const MAX_CHAIN_CHECKS_PER_TIP: usize = 5;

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
    Ok(filing::strings(&metadata, SIGHTINGS_KEY)
        .iter()
        .any(|seen| seen.lines().next() == Some(landing)))
}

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

/// Whether a live round on this candidate can still promote `master` or file its regression.
fn tip_can_finish_round(conn: &Connection, commit: &Commit, now: Timestamp) -> Result<bool> {
    let row: Option<(String, String, bool, bool)> = conn
        .query_row(
            "SELECT state, seen, observed_failures IS NOT NULL, failure IS NOT NULL
             FROM tips WHERE commit_sha = ?1",
            [commit.as_str()],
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
    Ok(true)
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

/// Lists the chain of failed tips since `landed_at` (from `tips.failure`) and each failing
/// check's regression ticket, so a four-hour master-lag worker can see when new regressions are
/// arriving faster than verification can promote `master`.
fn failed_tip_chain_note(conn: &Connection, landed_at: Timestamp) -> Result<String> {
    let mut select_tips = conn.prepare_cached(
        "SELECT commit_sha, coalesce(verified, seen), json_extract(failure, '$.checks')
         FROM tips
         WHERE state = 'failed'
           AND failure IS NOT NULL
           AND coalesce(verified, seen) >= ?1
         ORDER BY coalesce(verified, seen) ASC, commit_sha ASC",
    )?;
    let mut failed_tips = Vec::new();
    for row in select_tips.query_map([landed_at.to_string()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (commit, at, checks_json) = row?;
        let checks: Vec<ResultKey> = match checks_json {
            Some(json) => serde_json::from_str(&json)
                .map_err(|error| StoreError::Invalid(format!("stored tip failures: {error}")))?,
            None => Vec::new(),
        };
        failed_tips.push((commit, at, checks));
    }
    if failed_tips.is_empty() {
        return Ok(String::new());
    }
    let mut select_regressions = conn.prepare_cached(
        "SELECT r.check_name, r.ticket, coalesce(t.status, r.state)
         FROM regressions r
         LEFT JOIN tickets t ON t.id = r.ticket",
    )?;
    let mut regressions = BTreeMap::new();
    for row in select_regressions.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })? {
        let (check_name, ticket, status) = row?;
        regressions.insert(check_name, (ticket, status));
    }
    let mut note = format!("Failed tips since {landed_at}:\n\n");
    let omitted = failed_tips.len().saturating_sub(MAX_CHAIN_TIPS);
    if omitted > 0 {
        let _ = writeln!(note, "- ({omitted} earlier failed tips omitted)");
    }
    for (commit, at, checks) in failed_tips.iter().skip(omitted) {
        let mut parts = Vec::new();
        for key in checks.iter().take(MAX_CHAIN_CHECKS_PER_TIP) {
            let name = key.check.as_str();
            match regressions.get(name) {
                Some((ticket, status)) => parts.push(format!("`{name}` ({ticket}, {status})")),
                None => parts.push(format!("`{name}`")),
            }
        }
        if checks.len() > MAX_CHAIN_CHECKS_PER_TIP {
            parts.push(format!(
                "and {} more",
                checks.len() - MAX_CHAIN_CHECKS_PER_TIP
            ));
        }
        if parts.is_empty() {
            let _ = writeln!(note, "- `{commit}` at {at}");
        } else {
            let _ = writeln!(note, "- `{commit}` at {at}: {}", parts.join(", "));
        }
    }
    note.push('\n');
    Ok(note)
}

/// Files a justiciar ticket when a landing has waited [`MASTER_LAG_SECONDS`] for `master`.
/// When open regression tickets explain the stall, it tells the ones making progress and
/// escalates the ones that stalled. Once the stall reaches [`REGRESSION_EXPLAINS_SECONDS`],
/// it files or reopens the master-lag ticket even when regression tickets are open or a fix is
/// awaiting verification.
pub fn master_lag(conn: &mut Connection, now: Timestamp) -> Result<Vec<Filed>> {
    let Some((landed_at, ticket)) = oldest_unverified_landing(conn, now)? else {
        return Ok(Vec::new());
    };
    let waited = now.seconds_since(landed_at);
    if waited < MASTER_LAG_SECONDS {
        return Ok(Vec::new());
    }
    let past_regressions = waited >= REGRESSION_EXPLAINS_SECONDS;
    let minutes = waited / 60.0;
    let mut filed = Vec::new();
    let regressions = regression_stalls::open(conn, now)?;
    if !regressions.is_empty() {
        let mut progressing = Vec::new();
        for (regression, stall) in regressions {
            if let Some(stall) = stall {
                // A holder on a machine set off needs only the mechanical stop; a silent
                // machine may never receive one, so it still goes to a justiciar.
                if matches!(stall, Stall::HolderUnavailable(_))
                    && regression_stalls::stop_holder_on_off_machine(conn, &regression, now)?
                {
                    continue;
                }
                if let Some(entry) =
                    justiciar::file_regression_stall(conn, &regression, &stall, now)?
                {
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
        if !past_regressions {
            return Ok(filed);
        }
    }
    if super::freeze::covers_master_lag(conn, now)?
        || recently_closed_for(conn, &ticket, now)?
        || (!past_regressions && regression_fix_awaiting_verification(conn, landed_at, now)?)
    {
        return Ok(filed);
    }
    if waited < PROGRESSING_LAG_CAP_SECONDS
        && let Some(tip) = tips::candidate(conn)?
        && tip_can_finish_round(conn, &tip.commit, now)?
        && super::freeze::candidate_has_active_round(conn, &tip.commit, now)?
    {
        return Ok(filed);
    }
    let failures = tip_failure_note(conn, landed_at)?;
    let chain = if past_regressions {
        failed_tip_chain_note(conn, landed_at)?
    } else {
        String::new()
    };
    let ends = super::tip_round_ends::note(conn)?;
    let after_close = closed_with_landing(conn, &ticket)?;
    let body = format!(
        "`master` has not moved for {minutes:.0} minutes: ticket {ticket} landed at {landed_at} \
         and no tip since has been verified. Tip verification is the only thing that moves \
         `master`, so nothing reaches it, and no fix to Ignite is released from it, until \
         this is fixed.\n\n{failures}{chain}{ends}Landing a fix under this ticket releases it instead \
         of closing it while `master` still lacks {ticket}, and upkeep closes it once `master` \
         catches up. Look at the tip loop's state in `ignite status` and the daemon log on each \
         machine, the open regression and fleet tickets, and the dashboard's tips page. Read \
         `ignite guide justiciar` before anything else."
    );
    let filing = Filing {
        signature: Signature::of_subject(MASTER_LAG_SUBJECT, LABEL),
        // New check evidence goes on the existing ticket for this landing. The first line is
        // always the landing, which `recently_closed_for`, `closed_with_landing` and `holds_open`
        // read.
        evidence: [
            Some(ticket),
            (!failures.is_empty()).then_some(failures),
            (!chain.is_empty()).then_some(chain),
            after_close.map(|at| format!("after the close at {at}")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n"),
        fields: justiciar::fields(
            format!("master has not moved for {minutes:.0} minutes"),
            body,
        ),
        deps: Vec::new(),
        released: true,
        person: false,
    };
    filed.push(filing::file(conn, UPKEEP, &filing, now)?);
    Ok(filed)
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

fn is_master_lag_ticket(ticket: &Ticket) -> bool {
    let key = Signature::of_subject(MASTER_LAG_SUBJECT, LABEL).key();
    ticket
        .metadata
        .get(filing::SIGNATURE_KEY)
        .and_then(Value::as_str)
        == Some(key.as_str())
}

fn named_landing(ticket: &Ticket) -> Option<String> {
    justiciar::latest_sighting(ticket)
        .and_then(|sighting| sighting.lines().next().map(str::to_owned))
        .filter(|landing| !landing.is_empty())
}

/// Whether `master` still lacks `landing`: its ticket has a `landed_at` timestamp and no verified
/// tip has finished at or after that time.
fn landing_unverified(conn: &Connection, landing: &str) -> Result<bool> {
    let landed_at: Option<String> = conn
        .query_row(
            "SELECT landed_at FROM tickets WHERE id = ?1",
            [landing],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let Some(landed_at) = landed_at else {
        return Ok(false);
    };
    let landed_at = parse_time(&landed_at)?;
    let last_verified: Option<String> = conn
        .query_row(
            "SELECT max(verified) FROM tips WHERE state = 'verified' AND verified IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    match last_verified {
        Some(verified) => Ok(parse_time(&verified)? < landed_at),
        None => Ok(true),
    }
}

/// The unverified landing that keeps `ticket` open across `ignite land`, if `ticket` is an open
/// master-lag justiciar ticket whose named landing `master` still lacks.
pub fn held_open_landing(conn: &Connection, ticket: &str) -> Result<Option<String>> {
    let Some(loaded) = tickets::load(conn, ticket)? else {
        return Ok(None);
    };
    if loaded.status == Status::Closed || !is_master_lag_ticket(&loaded) {
        return Ok(None);
    }
    let Some(landing) = named_landing(&loaded) else {
        return Ok(None);
    };
    Ok(landing_unverified(conn, &landing)?.then_some(landing))
}

/// Whether landing `ticket` must leave it open: it is an open master-lag justiciar ticket whose
/// named landing `master` still lacks.
pub fn holds_open(conn: &Connection, ticket: &str) -> Result<bool> {
    Ok(held_open_landing(conn, ticket)?.is_some())
}

/// Closes an unassigned master-lag alert whose worker landed a fix or released it after
/// diagnosing the lag, once `master` holds the landing it names.
pub(super) fn close_held_open_caught_up(
    conn: &mut Connection,
    now: Timestamp,
) -> Result<Vec<String>> {
    let key = Signature::of_subject(MASTER_LAG_SUBJECT, LABEL).key();
    let ids = {
        let mut select = conn.prepare_cached(
            "SELECT id FROM tickets
             WHERE status != 'closed'
               AND assignee IS NULL
               AND (landed_at IS NOT NULL OR json_type(metadata, '$.' || ?2) = 'object')
               AND json_extract(metadata, '$.ignite_signature') = ?1
             ORDER BY id",
        )?;
        select
            .query_map([key.as_str(), DIAGNOSIS_KEY], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut closed = Vec::new();
    for id in ids {
        let Some(ticket) = tickets::load(conn, &id)? else {
            continue;
        };
        if ticket.status == Status::Closed || ticket.assignee.is_some() {
            continue;
        }
        let Some(landing) = named_landing(&ticket) else {
            continue;
        };
        if ticket.landed_at.is_none() && wait::diagnosed_landing(&ticket) != Some(landing.as_str())
        {
            continue;
        }
        if landing_unverified(conn, &landing)? {
            continue;
        }
        let request = BatchRequest {
            preconditions: vec![Precondition::Version {
                id: ticket.id,
                version: ticket.version,
            }],
            ops: vec![
                Operation::Comment {
                    id: id.clone(),
                    text: format!(
                        "`master` now holds landing {landing}. No worker holds this ticket, so \
                         upkeep closed it."
                    ),
                },
                Operation::Close {
                    id: id.clone(),
                    reason: format!("master caught up with landing {landing}"),
                    include_ready: false,
                },
            ],
        };
        if let BatchOutcome::Applied(_) =
            batch::apply(conn, &request, UPKEEP.actor, UPKEEP.machine, now)?
        {
            closed.push(id);
        }
    }
    Ok(closed)
}
