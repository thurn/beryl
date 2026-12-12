//! Leave freeze recovery with upkeep only while the selected tip can advance by itself.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use ignite_core::config::Os;
use ignite_core::ids::{Commit, Handle, TicketId};
use ignite_core::protocol::emergency::EmergencyScope;
use ignite_core::protocol::hub::{ResultKey, TipFailure};
use ignite_core::time::Timestamp;
use ignite_core::tipround::TIP_STALL_SECONDS;
use ignite_store::hub::{emergency, fleet, fleet_settings, tip_rounds, tips};
use ignite_store::{Result, StoreError};

use super::{belongs_to, caught_up, set_state, state};
use crate::upkeep::{platform_wait::WAIT_SCOPE_KEY, regression_stalls, regressions};

/// Heartbeats normally arrive every ten seconds. A silent daemon cannot vouch for a live round.
const ROUND_REPORT_SECONDS: f64 = 120.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Verification {
    /// Platforms already unavailable when the owner checked. Losing another platform can
    /// leave required results missing even if a round on the remaining platform advances.
    unavailable: BTreeSet<Os>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repair: Option<RepairWait>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RepairWait {
    evidence: RepairEvidence,
    until: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RepairEvidence {
    commit: Commit,
    failures: Vec<ResultKey>,
}

enum Progress {
    Verifying,
    Repairing(RepairEvidence),
}

/// Updates the freeze along with its owner's release. Ordinary releases clear the wait so
/// their next worker can act immediately.
pub(crate) fn release_recovery(
    conn: &Connection,
    ticket: &TicketId,
    park: bool,
    now: Timestamp,
) -> Result<()> {
    let Some(mut freeze) = state(conn)?.filter(|freeze| &freeze.ticket == ticket) else {
        return if park {
            Err(StoreError::Rejected(
                "only the landings freeze's recovery ticket can await tip verification".to_owned(),
            ))
        } else {
            Ok(())
        };
    };
    if !park && freeze.waiting.is_none() {
        return Ok(());
    }
    freeze.waiting = if park {
        if !emergency::in_force(conn, now)?.is_some_and(|current| {
            current.scope == EmergencyScope::Landings && belongs_to(&current, &freeze)
        }) {
            return Err(StoreError::Rejected(
                "the landings freeze has ended".to_owned(),
            ));
        }
        let unavailable = unavailable(conn, now)?;
        let repair = if caught_up(conn, freeze.since, now)? {
            None
        } else {
            match progress(conn, now)? {
                Some(Progress::Verifying) => None,
                Some(Progress::Repairing(evidence)) => Some(RepairWait {
                    evidence,
                    until: now.plus_seconds(TIP_STALL_SECONDS as f64),
                }),
                None => {
                    return Err(StoreError::Rejected(
                        "the selected tip has neither progressing verification nor an owned repair for every required failure".to_owned(),
                    ));
                }
            }
        };
        Some(Verification {
            unavailable,
            repair,
        })
    } else {
        None
    };
    set_state(conn, Some(&freeze))
}

/// The recovery ticket dispatch leaves to upkeep. Read live evidence on every offer so a
/// lost round, new failure or newly missing platform takes effect without waiting for a
/// periodic upkeep pass. On promotion, leave the ticket to the usual freeze closing path.
pub(crate) fn parked_recovery(conn: &Connection, now: Timestamp) -> Result<Option<TicketId>> {
    let Some(freeze) = state(conn)? else {
        return Ok(None);
    };
    let Some(waiting) = &freeze.waiting else {
        return Ok(None);
    };
    if caught_up(conn, freeze.since, now)? {
        return Ok(Some(freeze.ticket));
    }
    if !emergency::in_force(conn, now)?.is_some_and(|current| {
        current.scope == EmergencyScope::Landings && belongs_to(&current, &freeze)
    }) || !unavailable(conn, now)?.is_subset(&waiting.unavailable)
    {
        return Ok(None);
    }
    let parked = match progress(conn, now)? {
        Some(Progress::Verifying) => true,
        Some(Progress::Repairing(evidence)) => waiting
            .repair
            .as_ref()
            .is_some_and(|repair| now < repair.until && repair.evidence == evidence),
        None => false,
    };
    Ok(parked.then_some(freeze.ticket))
}

fn unavailable(conn: &Connection, now: Timestamp) -> Result<BTreeSet<Os>> {
    let settings = fleet_settings::settings(conn)?;
    let mut platforms = fleet_settings::unavailable_platforms(conn, &settings, now)?;
    platforms.extend(fleet_settings::checks_only_platforms(conn, &settings, now)?);
    Ok(platforms)
}

/// Whether an online, active machine is currently reporting non-stalled tip-round activity on
/// `commit`.
pub(crate) fn candidate_has_active_round(
    conn: &Connection,
    commit: &Commit,
    now: Timestamp,
) -> Result<bool> {
    Ok(!candidate_active_rounds(conn, commit, now)?.is_empty())
}

/// The advancing round on each reporting machine. Handles distinguish a replacement round on
/// the same commit from the verification a worker already investigated.
pub(crate) fn candidate_active_rounds(
    conn: &Connection,
    commit: &Commit,
    now: Timestamp,
) -> Result<BTreeMap<String, Handle>> {
    let settings = fleet_settings::settings(conn)?;
    let stuck = fleet_settings::storage_stuck_map(conn)?;
    let cutoff = now.plus_seconds(-ROUND_REPORT_SECONDS).to_string();
    let mut rounds = BTreeMap::new();
    for machine in fleet::machines(conn)? {
        if machine.last_seen <= cutoff
            || !fleet_settings::machine_online_and_active(&machine, &settings, &stuck, now)
        {
            continue;
        }
        if let Some(activity) = tip_rounds::activity(conn, &machine.id)?
            && &activity.commit == commit
            && now.seconds_since(activity.progress_at) < TIP_STALL_SECONDS as f64
        {
            rounds.insert(machine.id, activity.handle);
        }
    }
    Ok(rounds)
}

fn progress(conn: &Connection, now: Timestamp) -> Result<Option<Progress>> {
    let Some(tip) = tips::candidate(conn)?.filter(|tip| tip.failed_descendant().is_none()) else {
        return Ok(None);
    };
    let Some((failures, seen)) = candidate_failures(conn, &tip.commit)? else {
        return Ok(None);
    };
    let Some(waiting_on_repair) = failures_accounted_for(conn, &failures, seen, now)? else {
        return Ok(None);
    };
    if !regression_stalls::open_repairs(conn, now)?
        .values()
        .all(|status| status.owned && status.stall.is_none())
    {
        return Ok(None);
    }
    if waiting_on_repair {
        return Ok(Some(Progress::Repairing(RepairEvidence {
            commit: tip.commit,
            failures,
        })));
    }
    Ok(candidate_has_active_round(conn, &tip.commit, now)?.then_some(Progress::Verifying))
}

/// A tip's state, failure, observed failures, whether a platform wait names it, and when the
/// hub first saw it.
type CandidateRow = (String, Option<String>, Option<String>, bool, String);

/// The failures recorded at the candidate `commit`, with when the hub first saw it.
fn candidate_failures(
    conn: &Connection,
    commit: &Commit,
) -> Result<Option<(Vec<ResultKey>, Timestamp)>> {
    let row: Option<CandidateRow> = conn
        .query_row(
            "SELECT state, failure, observed_failures,
                    EXISTS (
                      SELECT 1 FROM tickets WHERE status != 'closed'
                        AND json_extract(metadata, '$.' || ?2 || '.commit') = ?1
                    ),
                    seen
             FROM tips WHERE commit_sha = ?1",
            params![commit.as_str(), WAIT_SCOPE_KEY],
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
    let Some((state, failure, observed_failures, has_platform_wait, seen)) = row else {
        return Ok(None);
    };
    if has_platform_wait || !matches!(state.as_str(), "seen" | "verifying" | "failed") {
        return Ok(None);
    }
    let failures = recorded_failures(failure.as_deref(), observed_failures.as_deref())?;
    let seen = Timestamp::parse(&seen)
        .map_err(|error| StoreError::Invalid(format!("tip seen time {seen:?}: {error}")))?;
    Ok((state != "failed" || !failures.is_empty()).then_some((failures, seen)))
}

fn recorded_failures(
    failure: Option<&str>,
    observed_failures: Option<&str>,
) -> Result<Vec<ResultKey>> {
    let mut keys = Vec::new();
    if let Some(raw) = failure {
        let parsed: TipFailure = serde_json::from_str(raw)
            .map_err(|error| StoreError::Invalid(format!("tip failure: {error}")))?;
        keys.extend(parsed.checks);
    }
    if let Some(raw) = observed_failures {
        let parsed: Vec<ResultKey> = serde_json::from_str(raw)
            .map_err(|error| StoreError::Invalid(format!("observed tip failures: {error}")))?;
        keys.extend(parsed);
    }
    keys.sort_by(|left, right| {
        (left.check.as_str(), left.hash.as_str(), left.platform).cmp(&(
            right.check.as_str(),
            right.hash.as_str(),
            right.platform,
        ))
    });
    keys.dedup();
    Ok(keys)
}

/// Each required failure needs a progressing regression owner, or a regression ticket that
/// closed with a landing after the candidate was `seen`: that fix is in a newer tip, which
/// tip verification selects next. Report whether any such check is still enabled, which means
/// the candidate needs a repair before it can verify.
fn failures_accounted_for(
    conn: &Connection,
    failures: &[ResultKey],
    seen: Timestamp,
    now: Timestamp,
) -> Result<Option<bool>> {
    if failures.is_empty() {
        return Ok(Some(false));
    }
    let settings = fleet_settings::settings(conn)?;
    let deferred = fleet_settings::unavailable_platforms(conn, &settings, now)?;
    let mut check_state = conn.prepare_cached("SELECT state FROM checks WHERE name = ?1")?;
    let mut regression_ticket = conn.prepare_cached(
        "SELECT r.ticket FROM regressions r JOIN tickets t ON t.id = r.ticket
         WHERE r.check_name = ?1 AND r.state IN (?2, ?3) AND t.status != 'closed'
           AND (r.platform IS NULL OR r.platform = ?4)",
    )?;
    let mut waiting_on_repair = false;
    let mut repair_tickets = BTreeSet::new();
    for key in failures {
        if key.platform.is_some_and(|os| deferred.contains(&os)) {
            continue;
        }
        let state: Option<String> = check_state
            .query_row([key.check.as_str()], |row| row.get(0))
            .optional()?;
        waiting_on_repair |= state.as_deref() != Some("off");
        let ticket: Option<String> = regression_ticket
            .query_row(
                params![
                    key.check.as_str(),
                    tips::OPEN,
                    tips::REOPENED,
                    key.platform.map(Os::as_str).unwrap_or_default()
                ],
                |row| row.get(0),
            )
            .optional()?;
        match ticket {
            Some(ticket) => {
                repair_tickets.insert(ticket);
            }
            None if regression_repaired(conn, key, seen)? => {}
            None => return Ok(None),
        }
    }
    for ticket in repair_tickets {
        if !regression_stalls::is_owned_and_progressing(conn, &ticket, now)? {
            return Ok(None);
        }
    }
    Ok(Some(waiting_on_repair))
}

/// Whether `key`'s regression ticket closed with a landing after the failing tip was `seen`.
fn regression_repaired(conn: &Connection, key: &ResultKey, seen: Timestamp) -> Result<bool> {
    Ok(regressions::repaired_after(conn, key.check.as_str(), seen)?.is_some())
}
