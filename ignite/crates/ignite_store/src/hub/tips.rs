//! Tips: each new `staging` commit, its verification claims and its state, regressions, and
//! which ticket landed each commit a culprit search looks at.
//!
//! A claim names one batch of one family's checks at one tip. It expires, so a machine that
//! stops (or is shut down) does not hold a batch forever, and another machine can take it.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use ignite_core::config::Os;
use ignite_core::ids::{Commit, MachineId, TicketId};
use ignite_core::protocol::hub::{
    LandedCommit, RegressionReport, TipCheckFailures, TipClaim, TipClaimReply, TipState,
    TipUnclaimed, TipUnclaimedReply, TipVerified,
};
use ignite_core::time::Timestamp;

use crate::hub::{meta, results::parse};
use crate::{Result, StoreError};

use super::tip_candidate::{CANDIDATE_KEY, see_candidate};
pub use super::tip_candidate::{
    allow_newer_candidate, candidate, return_to_switched_off, update_candidate,
    update_legacy_candidate,
};

/// How long a claim holds its batch.
pub const CLAIM_SECONDS: f64 = 900.0;

/// A regression's states: `open` when filed, `fixed` once the check passes at a later tip,
/// `retired` once an explicit audited retirement settles a deleted check, and `reopened` when it
/// fails again after that.
pub const OPEN: &str = "open";
pub const FIXED: &str = "fixed";
pub const RETIRED: &str = "retired";
pub const REOPENED: &str = "reopened";

fn tip_state_text(state: TipState) -> &'static str {
    match state {
        TipState::Seen => "seen",
        TipState::Verifying => "verifying",
        TipState::Verified => "verified",
        TipState::Failed => "failed",
    }
}

/// Records a new tip as seen. A tip already known keeps its state and its first-seen time.
pub fn seen(conn: &Connection, commit: &str, now: Timestamp) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO tips (commit_sha, seen, verified, state) VALUES (?1, ?2, NULL, 'seen')",
        params![commit, now.to_string()],
    )?;
    Ok(())
}

/// Records failed required result keys. If this is the active candidate, it can give way to
/// newer staging, unless every key has an open regression ticket (see
/// [`super::tip_candidate::any_unticketed`]). A batch that finishes after replacement still
/// belongs to its original tip.
pub fn note_check_failures(conn: &mut Connection, report: &TipCheckFailures) -> Result<()> {
    if report.checks.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let checks = serde_json::to_string(&report.checks)
        .map_err(|error| StoreError::Invalid(format!("observed tip failures: {error}")))?;
    let recorded = tx.execute(
        "UPDATE tips SET observed_failures = (SELECT json_group_array(json(value)) FROM (
             SELECT value FROM json_each(observed_failures)
             UNION SELECT value FROM json_each(?2)
         ))
         WHERE commit_sha = ?1 AND state != 'verified'",
        params![report.commit.as_str(), checks],
    )?;
    if recorded != 0
        && super::tip_candidate::any_unticketed(&tx, &report.checks)?
        && let Some(mut selected) = candidate(&tx)?.filter(|tip| {
            tip.commit == report.commit
                && !tip.retry_on_new_tip
                && tip.failed_descendant().is_none()
        })
    {
        selected.retry_on_new_tip = true;
        meta::put(&tx, CANDIDATE_KEY, &selected)?;
    }
    tx.commit()?;
    Ok(())
}

/// Reports failures observed at the selected candidate without changing its verification state.
pub fn candidate_failures(conn: &Connection) -> Result<Option<TipCheckFailures>> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT t.commit_sha, t.observed_failures
             FROM tips t JOIN meta m ON t.commit_sha = json_extract(m.value, '$.commit')
             WHERE m.key = ?1 AND t.observed_failures IS NOT NULL
               AND t.state IN ('seen', 'verifying', 'failed')",
            [CANDIDATE_KEY],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    row.map(|(commit, checks)| {
        let checks = serde_json::from_str(&checks)
            .map_err(|error| StoreError::Invalid(format!("observed tip failures: {error}")))?;
        Ok(TipCheckFailures {
            commit: parse("tip", &commit)?,
            checks,
        })
    })
    .transpose()
}

/// The latest failed required checks in this lag episode, for context while a newer
/// candidate collects its own results. The boolean says whether the round recorded a verdict.
pub fn latest_failure(
    conn: &Connection,
    since: Timestamp,
) -> Result<Option<(TipCheckFailures, bool)>> {
    let row: Option<(String, String, bool)> = conn
        .query_row(
            "SELECT commit_sha, coalesce(json_extract(failure, '$.checks'), observed_failures),
                    failure IS NOT NULL
             FROM tips
             WHERE coalesce(verified, seen) >= ?1
               AND (failure IS NOT NULL OR observed_failures IS NOT NULL)
             ORDER BY coalesce(verified, seen) DESC, commit_sha DESC LIMIT 1",
            [since.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    row.map(|(commit, checks, completed)| {
        let checks = serde_json::from_str(&checks)
            .map_err(|error| StoreError::Invalid(format!("stored tip failures: {error}")))?;
        Ok((
            TipCheckFailures {
                commit: parse("tip", &commit)?,
                checks,
            },
            completed,
        ))
    })
    .transpose()
}

/// Grants the claim if no unexpired claim by another machine holds the same batch. A machine
/// that claims its own batch again has it renewed. A claim also marks a tip that was only seen
/// as `verifying`.
///
/// A [`TipClaim::sole`] claim is also refused while another machine, and not the asking one,
/// holds an unexpired claim on any batch of the family at the tip, and the reply names that
/// machine. Both macOS verifiers
/// used to build the client at most tip commits, each for the batches the other had not claimed
/// yet, although one of them would have run every batch within the tip budget.
pub fn claim(conn: &Connection, claim: &TipClaim, now: Timestamp) -> Result<TipClaimReply> {
    if claim.sole
        && let Some((builder, expires)) = family_builder(conn, claim, now)?
    {
        return Ok(TipClaimReply {
            granted: false,
            expires_at: Some(expires),
            builder: Some(builder),
        });
    }
    let held: Option<(String, String)> = conn
        .query_row(
            "SELECT machine, expires_at FROM tip_claims
             WHERE commit_sha = ?1 AND family = ?2 AND batch = ?3",
            params![claim.commit.as_str(), claim.family, claim.batch],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((machine, expires_at)) = held {
        let expires: Timestamp = parse("time", &expires_at)?;
        if expires > now && machine != claim.machine.as_str() {
            return Ok(TipClaimReply {
                granted: false,
                expires_at: Some(expires),
                builder: None,
            });
        }
    }
    let expires = now.plus_seconds(CLAIM_SECONDS);
    conn.execute(
        "INSERT OR REPLACE INTO tip_claims (commit_sha, family, batch, machine, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            claim.commit.as_str(),
            claim.family,
            claim.batch,
            claim.machine.as_str(),
            expires.to_string()
        ],
    )?;
    seen(conn, claim.commit.as_str(), now)?;
    conn.execute(
        "UPDATE tips SET state = 'verifying' WHERE commit_sha = ?1 AND state = 'seen'",
        params![claim.commit.as_str()],
    )?;
    Ok(TipClaimReply {
        granted: true,
        expires_at: Some(expires),
        builder: None,
    })
}

/// Another machine with an unexpired claim on any batch of `claim`'s family at its tip, and when
/// that claim expires, unless the asking machine holds one there too: it has built the family's
/// products already, so going on costs no second build. A machine that stops renewing its
/// claims stops counting here once they expire, so its family's work moves to another.
fn family_builder(
    conn: &Connection,
    claim: &TipClaim,
    now: Timestamp,
) -> Result<Option<(MachineId, Timestamp)>> {
    let mut held = conn.prepare_cached(
        "SELECT machine, expires_at FROM tip_claims WHERE commit_sha = ?1 AND family = ?2",
    )?;
    let rows = held.query_map(params![claim.commit.as_str(), claim.family], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut builder = None;
    for row in rows {
        let (machine, expires_at) = row?;
        let expires: Timestamp = parse("time", &expires_at)?;
        if expires <= now {
            continue;
        }
        if machine == claim.machine.as_str() {
            return Ok(None);
        }
        if builder.is_none() {
            builder = Some((parse("machine", &machine)?, expires));
        }
    }
    Ok(builder)
}

/// The checks of `ask` that still need a run at its tip: those whose batch no other machine
/// holds an unexpired claim on, and whose result key has no stored result. A tip round asks
/// before it builds a family, and skips the family when none are left.
pub fn unclaimed(
    conn: &Connection,
    ask: &TipUnclaimed,
    now: Timestamp,
) -> Result<TipUnclaimedReply> {
    let mut holder = conn.prepare_cached(
        "SELECT machine, expires_at FROM tip_claims
         WHERE commit_sha = ?1 AND family = ?2 AND batch = ?3",
    )?;
    let mut checks = Vec::new();
    for batch in &ask.batches {
        let held: Option<(String, String)> = holder
            .query_row(
                params![ask.commit.as_str(), ask.family, batch.batch],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((machine, expires_at)) = held {
            let expires: Timestamp = parse("time", &expires_at)?;
            if expires > now && machine != ask.machine.as_str() {
                continue;
            }
        }
        let stored = crate::hub::results::stored(conn, &batch.checks)?;
        checks.extend(
            batch
                .checks
                .iter()
                .zip(stored)
                .filter(|(_, stored)| !stored)
                .map(|(key, _)| key.check.clone()),
        );
    }
    Ok(TipUnclaimedReply { checks })
}

/// Sets a tip's state. `verified` and `failed` also record when verification finished, and
/// mark every older tip still `seen` or `verifying` as `superseded`: tips in between are never
/// verified one by one, and leaving them `verifying` showed stale work on the dashboard and
/// made the hub's upkeep blame silent machines for them. A recovered tip keeps its failure
/// evidence, and a slower round cannot mark the verified commit failed again.
pub fn verified(conn: &Connection, verified: &TipVerified, now: Timestamp) -> Result<()> {
    let selected = if verified.failed_descendant.is_none() {
        candidate(conn)?.filter(|selected| selected.commit == verified.commit)
    } else {
        None
    };
    let failed_descendant = verified.failed_descendant.as_ref().or_else(|| {
        selected
            .as_ref()
            .and_then(|selected| selected.failed_descendant())
    });
    see_candidate(conn, &verified.commit, failed_descendant, now)?;
    let finished = matches!(verified.state, TipState::Verified | TipState::Failed);
    let passes = if failed_descendant.is_some() {
        (verified.state == TipState::Verified).then(|| "[]".to_owned())
    } else {
        verified
            .regression_passes
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| StoreError::Invalid(error.to_string()))?
    };
    let absences = if failed_descendant.is_some() {
        (verified.state == TipState::Verified).then(|| "[]".to_owned())
    } else {
        verified
            .regression_absences
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| StoreError::Invalid(error.to_string()))?
    };
    let failure = verified
        .failure
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|error| StoreError::Invalid(format!("a tip's failed checks: {error}")))?;
    let updated = conn.execute(
        "UPDATE tips SET state = ?2, verified = CASE WHEN ?3 THEN ?4 ELSE NULL END,
         regression_passes = CASE
           WHEN ?2 NOT IN ('verified', 'failed') THEN NULL
           WHEN ?5 IS NULL THEN regression_passes
           WHEN ?5 = '[]' AND state = 'verified' AND regression_passes IS NULL THEN NULL
           ELSE (SELECT json_group_array(json(value)) FROM (
             SELECT value FROM json_each(regression_passes)
             UNION SELECT value FROM json_each(?5)
           ))
         END,
         regression_absences = CASE
           WHEN ?2 NOT IN ('verified', 'failed') THEN NULL
           WHEN ?7 IS NULL THEN regression_absences
           WHEN ?7 = '[]' AND state = 'verified' AND regression_absences IS NULL THEN NULL
           ELSE (SELECT json_group_array(value) FROM (
             SELECT value FROM json_each(regression_absences)
             UNION SELECT value FROM json_each(?7)
           ))
         END,
         failure = CASE WHEN ?2 = 'failed' THEN coalesce(?6, failure) ELSE failure END,
         observed_failures = CASE WHEN ?2 != 'verified' THEN observed_failures END
         WHERE commit_sha = ?1 AND (state != 'verified' OR ?2 = 'verified')",
        params![
            verified.commit.as_str(),
            tip_state_text(verified.state),
            finished,
            now.to_string(),
            passes,
            failure,
            absences,
        ],
    )?;
    if finished && updated != 0 && failed_descendant.is_none() {
        conn.execute(
            "UPDATE tips SET state = 'superseded'
             WHERE state IN ('seen', 'verifying')
               AND seen < (SELECT seen FROM tips WHERE commit_sha = ?1)",
            params![verified.commit.as_str()],
        )?;
    }
    Ok(())
}

/// Records a regression against the ticket filed for it. A check with no regression gets an
/// open one. A fixed regression that fails again is reopened under its old ticket, with the new
/// first bad commit and last good commit. One already open or reopened is left as it is.
pub fn regression(conn: &Connection, report: &RegressionReport, ticket: &str) -> Result<()> {
    let state: Option<String> = conn
        .query_row(
            "SELECT state FROM regressions WHERE check_name = ?1",
            params![report.check.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    match state.as_deref() {
        None => {
            conn.execute(
                "INSERT INTO regressions
                    (check_name, ticket, first_bad, last_good, state, platform, culprit_ticket, failure_output)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    report.check.as_str(),
                    ticket,
                    report.first_bad.as_str(),
                    report.last_good.as_str(),
                    OPEN,
                    report.platform.map(Os::as_str).unwrap_or_default(),
                    report.caused_by.as_ref().map(TicketId::as_str),
                    report.output,
                ],
            )?;
        }
        Some(FIXED | RETIRED) => {
            conn.execute(
                "UPDATE regressions SET state = ?2, first_bad = ?3, last_good = ?4, platform = ?5,
                    culprit_ticket = ?6, failure_output = ?7, landing_attribution = NULL
                 WHERE check_name = ?1",
                params![
                    report.check.as_str(),
                    REOPENED,
                    report.first_bad.as_str(),
                    report.last_good.as_str(),
                    report.platform.map(Os::as_str).unwrap_or_default(),
                    report.caused_by.as_ref().map(TicketId::as_str),
                    report.output,
                ],
            )?;
        }
        Some(OPEN | REOPENED) => {}
        Some(other) => {
            return Err(StoreError::Invalid(format!(
                "stored regression state {other:?}"
            )));
        }
    }
    Ok(())
}

/// Marks a check's regression fixed, after the check passes at a later tip.
pub fn regression_fixed(conn: &Connection, check: &str) -> Result<()> {
    conn.execute(
        "UPDATE regressions SET state = ?2, landing_attribution = NULL
         WHERE check_name = ?1 AND state != ?2",
        params![check, FIXED],
    )?;
    Ok(())
}

/// Marks a check's regression retired, after an explicit audited retirement backed by a
/// successful authoritative listing confirming the check was deleted.
pub fn regression_retired(conn: &Connection, check: &str) -> Result<()> {
    conn.execute(
        "UPDATE regressions SET state = ?2, landing_attribution = NULL
         WHERE check_name = ?1 AND state != ?2",
        params![check, RETIRED],
    )?;
    Ok(())
}

/// Each check whose regression is active (neither fixed nor retired), with its ticket and whether
/// the check is switched off, for the tickets that are not closed, as [`open_regressions`] lists
/// them.
pub fn open_regression_states(conn: &Connection) -> Result<Vec<(String, String, bool)>> {
    let mut statement = conn.prepare(
        "SELECT r.check_name, r.ticket, coalesce(c.state = 'off', false)
         FROM regressions r JOIN tickets t ON t.id = r.ticket
         LEFT JOIN checks c ON c.name = r.check_name
         WHERE t.status != 'closed' AND r.state IN (?1, ?2) ORDER BY r.check_name",
    )?;
    let rows = statement
        .query_map(params![OPEN, REOPENED], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Each check whose regression is active (neither fixed nor retired), with its ticket, for the
/// tickets that are not closed. A check the hub added to another check's ticket is listed with
/// that ticket.
pub fn open_regressions(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut statement = conn.prepare(
        "SELECT r.check_name, r.ticket FROM regressions r JOIN tickets t ON t.id = r.ticket
         WHERE t.status != 'closed' AND r.state IN (?1, ?2) ORDER BY r.check_name",
    )?;
    let rows = statement
        .query_map(params![OPEN, REOPENED], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// The ticket whose landing recorded each of `commits`, in the order asked, leaving out commits
/// no landing recorded. A commit recorded by two landings belongs to the later one.
pub fn landed_commits(conn: &Connection, commits: &[Commit]) -> Result<Vec<LandedCommit>> {
    let wanted: Vec<&str> = commits.iter().map(Commit::as_str).collect();
    let wanted = serde_json::to_string(&wanted).map_err(|e| StoreError::Invalid(e.to_string()))?;
    let mut statement = conn.prepare(
        "SELECT landed_commit.value, tickets.id, json_extract(tickets.landed, '$.gated_base')
         FROM tickets, json_each(tickets.landed, '$.commits') AS landed_commit
         WHERE tickets.landed IS NOT NULL
           AND landed_commit.value IN (SELECT value FROM json_each(?1))
         ORDER BY tickets.landed_at, tickets.id",
    )?;
    let mut owner: std::collections::HashMap<String, (String, Option<String>)> =
        std::collections::HashMap::new();
    for row in statement.query_map(params![wanted], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })? {
        let (commit, ticket, gated_base): (String, String, Option<String>) = row?;
        owner.insert(commit, (ticket, gated_base));
    }
    commits
        .iter()
        .filter_map(|commit| {
            owner.get(commit.as_str()).map(|(ticket, gated_base)| {
                Ok(LandedCommit {
                    commit: commit.clone(),
                    ticket: parse("ticket", ticket)?,
                    gated_base: gated_base
                        .as_deref()
                        .map(|base| parse("gated_base", base))
                        .transpose()?,
                })
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "tips_tests.rs"]
mod tests;
