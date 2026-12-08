//! Keep an investigated master-lag alert available to upkeep while verification or repairs progress.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use ignite_core::ids::{Commit, Handle};
use ignite_core::protocol::hub::{ResultKey, TipCheckFailures};
use ignite_core::protocol::tickets::Ticket;
use ignite_core::time::Timestamp;
use ignite_core::tipround::{TIP_STALL_SECONDS, TipCandidate};
use ignite_store::hub::tips;
use ignite_store::{Result, StoreError};

use super::{
    is_master_lag_ticket, landing_unverified, named_landing, oldest_unverified_landing,
    regression_stalls, tip_can_finish_round,
};
use crate::upkeep::freeze::{FREEZE_SECONDS, candidate_active_rounds, covers_master_lag};
use crate::upkeep::platform_wait::WAIT_SCOPE_KEY;

pub(crate) const DIAGNOSIS_KEY: &str = "ignite_master_lag_diagnosis";

#[derive(Deserialize, Serialize)]
struct Diagnosis {
    landing: String,
    until: Timestamp,
    verification: Option<Verification>,
}

#[derive(Deserialize, Serialize)]
struct Verification {
    rounds: BTreeMap<String, Handle>,
    evidence: Evidence,
}

#[derive(Deserialize, PartialEq, Serialize)]
struct Evidence {
    candidate: TipCandidate,
    candidate_failures: Option<TipCheckFailures>,
    completed_checks: Option<Vec<ResultKey>>,
    latest_failure: Option<(TipCheckFailures, bool)>,
    regressions: Vec<(String, String)>,
    repairs: BTreeMap<String, bool>,
}

/// Records the evidence when a worker gives an investigated alert back with no work to land.
/// The diagnosis also lets upkeep close the released alert if the named landing is verified.
pub(crate) fn diagnose_release(
    conn: &Connection,
    ticket: &Ticket,
    now: Timestamp,
) -> Result<Option<Value>> {
    if !is_master_lag_ticket(ticket) {
        return Ok(None);
    }
    let Some(landing) = named_landing(ticket) else {
        return Ok(None);
    };
    let diagnosis = Diagnosis {
        verification: verification(conn, &landing, now)?,
        landing,
        until: now.plus_seconds(TIP_STALL_SECONDS as f64),
    };
    serde_json::to_value(diagnosis)
        .map(Some)
        .map_err(|error| StoreError::Invalid(format!("master-lag diagnosis: {error}")))
}

pub(super) fn diagnosed_landing(ticket: &Ticket) -> Option<&str> {
    ticket.metadata.get(DIAGNOSIS_KEY)?.get("landing")?.as_str()
}

/// Reads live evidence on each offer so changes take effect before the next upkeep pass. Once
/// the landing is verified, leave the alert to upkeep even if its redispatch wait expired.
pub(crate) fn parked(conn: &Connection, ticket: &Ticket, now: Timestamp) -> Result<bool> {
    let Some(raw) = ticket.metadata.get(DIAGNOSIS_KEY) else {
        return Ok(false);
    };
    let diagnosis: Diagnosis = Diagnosis::deserialize(raw)
        .map_err(|error| StoreError::Invalid(format!("master-lag diagnosis: {error}")))?;
    if !is_master_lag_ticket(ticket)
        || named_landing(ticket).as_deref() != Some(diagnosis.landing.as_str())
    {
        return Ok(false);
    }
    if !landing_unverified(conn, &diagnosis.landing)? {
        return Ok(true);
    }
    // The six-hour limit wakes this alert to escalate a stall. Once an automatic freeze
    // has taken over that stall, assigning the alert again duplicates freeze recovery.
    if covers_master_lag(conn, now)?
        && oldest_unverified_landing(conn, now)?
            .is_some_and(|(_, oldest)| oldest == diagnosis.landing)
    {
        return Ok(true);
    }
    if now >= diagnosis.until {
        return Ok(false);
    }
    let Some(previous) = diagnosis.verification else {
        return Ok(false);
    };
    Ok(
        verification(conn, &diagnosis.landing, now)?.is_some_and(|current| {
            current.evidence == previous.evidence
                && (current.evidence.completed_checks.is_some()
                    || current
                        .rounds
                        .iter()
                        .any(|(machine, handle)| previous.rounds.get(machine) == Some(handle)))
        }),
    )
}

fn verification(conn: &Connection, landing: &str, now: Timestamp) -> Result<Option<Verification>> {
    let Some((landed_at, oldest)) = oldest_unverified_landing(conn, now)? else {
        return Ok(None);
    };
    if oldest != landing || now.seconds_since(landed_at) >= FREEZE_SECONDS {
        return Ok(None);
    }
    let Some(candidate) = tips::candidate(conn)? else {
        return Ok(None);
    };
    // A completed failure has no round left to make progress. Its required repairs must
    // all have progressing owners for the alert to wait.
    let completed_checks = completed_checks(conn, &candidate.commit)?;
    let rounds = if let Some(checks) = &completed_checks {
        if checks.is_empty() {
            return Ok(None);
        }
        BTreeMap::new()
    } else {
        if !tip_can_finish_round(conn, &candidate.commit, now)? {
            return Ok(None);
        }
        let rounds = candidate_active_rounds(conn, &candidate.commit, now)?;
        if rounds.is_empty() {
            return Ok(None);
        }
        rounds
    };
    let blocked_platform: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM tickets WHERE status != 'closed'
                         AND json_extract(metadata, '$.' || ?1 || '.commit') = ?2)",
        [WAIT_SCOPE_KEY, candidate.commit.as_str()],
        |row| row.get(0),
    )?;
    if blocked_platform {
        return Ok(None);
    }
    let repairs = regression_stalls::open_repairs(conn, now)?;
    if repairs.values().any(|status| status.stall.is_some()) {
        return Ok(None);
    }
    let regressions = tips::open_regressions(conn)?;
    let candidate_failures = tips::candidate_failures(conn)?;
    let observed_checks = candidate_failures.iter().flat_map(|report| &report.checks);
    let failed_checks: BTreeSet<_> = completed_checks
        .iter()
        .flatten()
        .chain(observed_checks)
        .map(|key| key.check.as_str())
        .collect();
    for check in failed_checks {
        let Some((_, repair)) = regressions.iter().find(|(name, _)| name == check) else {
            return Ok(None);
        };
        if !regression_stalls::is_owned_and_progressing(conn, repair, now)? {
            return Ok(None);
        }
    }
    Ok(Some(Verification {
        rounds,
        evidence: Evidence {
            candidate,
            candidate_failures,
            completed_checks,
            latest_failure: tips::latest_failure(conn, landed_at)?,
            regressions,
            repairs: repairs
                .into_iter()
                .map(|(id, status)| (id, status.owned))
                .collect(),
        },
    }))
}

/// Read the selected commit's completed failures even if another tip reported more recently.
fn completed_checks(conn: &Connection, commit: &Commit) -> Result<Option<Vec<ResultKey>>> {
    let checks: Option<String> = conn
        .query_row(
            "SELECT json_extract(failure, '$.checks') FROM tips
             WHERE commit_sha = ?1 AND state IN ('seen', 'verifying', 'failed')
               AND failure IS NOT NULL",
            [commit.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    checks
        .map(|checks| {
            serde_json::from_str(&checks)
                .map_err(|error| StoreError::Invalid(format!("stored tip failures: {error}")))
        })
        .transpose()
}
