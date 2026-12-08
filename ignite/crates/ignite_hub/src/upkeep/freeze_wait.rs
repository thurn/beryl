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
use crate::upkeep::{platform_wait::WAIT_SCOPE_KEY, regression_stalls};

/// Heartbeats normally arrive every ten seconds. A silent daemon cannot vouch for a live round.
const ROUND_REPORT_SECONDS: f64 = 120.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Verification {
    /// Platforms already unavailable when the owner checked. Losing another platform can
    /// leave required results missing even if a round on the remaining platform advances.
    unavailable: BTreeSet<Os>,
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
        if !caught_up(conn, freeze.since, now)? && !progressing(conn, now)? {
            return Err(StoreError::Rejected(
                "the selected tip has no progressing verification round free of actionable failures"
                    .to_owned(),
            ));
        }
        Some(Verification { unavailable })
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
    if caught_up(conn, freeze.since, now)?
        || (emergency::in_force(conn, now)?.is_some_and(|current| {
            current.scope == EmergencyScope::Landings && belongs_to(&current, &freeze)
        }) && unavailable(conn, now)?.is_subset(&waiting.unavailable)
            && progressing(conn, now)?)
    {
        return Ok(Some(freeze.ticket));
    }
    Ok(None)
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

fn progressing(conn: &Connection, now: Timestamp) -> Result<bool> {
    let Some(tip) = tips::candidate(conn)?.filter(|tip| tip.failed_descendant().is_none()) else {
        return Ok(false);
    };
    if !candidate_can_advance(conn, &tip.commit, now)?
        || !candidate_has_active_round(conn, &tip.commit, now)?
    {
        return Ok(false);
    }
    Ok(regression_stalls::open_repairs(conn, now)?
        .values()
        .all(|status| status.owned && status.stall.is_none()))
}

fn candidate_can_advance(conn: &Connection, commit: &Commit, now: Timestamp) -> Result<bool> {
    let row: Option<(String, Option<String>, Option<String>, bool)> = conn
        .query_row(
            "SELECT state, failure, observed_failures,
                    EXISTS (
                      SELECT 1 FROM tickets WHERE status != 'closed'
                        AND json_extract(metadata, '$.' || ?2 || '.commit') = ?1
                    )
             FROM tips WHERE commit_sha = ?1",
            params![commit.as_str(), WAIT_SCOPE_KEY],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((state, failure, observed_failures, has_platform_wait)) = row else {
        return Ok(false);
    };
    if has_platform_wait || !matches!(state.as_str(), "seen" | "verifying" | "failed") {
        return Ok(false);
    }
    let failures = recorded_failures(failure.as_deref(), observed_failures.as_deref())?;
    if state == "failed" && failures.is_empty() {
        return Ok(false);
    }
    if failures.is_empty() {
        return Ok(true);
    }
    failures_accounted_for(conn, &failures, now)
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
    Ok(keys)
}

/// Every recorded failure on the selected candidate must no longer block verification (either its
/// platform is deferred or its check is switched off) and, when switched off on a required
/// platform, must be accounted for by an open regression with a progressing owner.
fn failures_accounted_for(
    conn: &Connection,
    failures: &[ResultKey],
    now: Timestamp,
) -> Result<bool> {
    let settings = fleet_settings::settings(conn)?;
    let deferred = fleet_settings::unavailable_platforms(conn, &settings, now)?;
    let mut check_state = conn.prepare_cached("SELECT state FROM checks WHERE name = ?1")?;
    let mut regression_ticket = conn.prepare_cached(
        "SELECT r.ticket FROM regressions r JOIN tickets t ON t.id = r.ticket
         WHERE r.check_name = ?1 AND r.state IN (?2, ?3) AND t.status != 'closed'",
    )?;
    let mut repair_tickets = BTreeSet::new();
    for key in failures {
        if key.platform.is_some_and(|os| deferred.contains(&os)) {
            continue;
        }
        let state: Option<String> = check_state
            .query_row([key.check.as_str()], |row| row.get(0))
            .optional()?;
        if state.as_deref() != Some("off") {
            return Ok(false);
        }
        let ticket: Option<String> = regression_ticket
            .query_row(
                params![key.check.as_str(), tips::OPEN, tips::REOPENED],
                |row| row.get(0),
            )
            .optional()?;
        let Some(ticket) = ticket else {
            return Ok(false);
        };
        repair_tickets.insert(ticket);
    }
    for ticket in repair_tickets {
        if !regression_stalls::is_owned_and_progressing(conn, &ticket, now)? {
            return Ok(false);
        }
    }
    Ok(true)
}
