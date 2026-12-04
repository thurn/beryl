//! Leave freeze recovery with upkeep only while the selected tip can advance by itself.

use std::collections::BTreeSet;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use ignite_core::config::Os;
use ignite_core::ids::{Commit, TicketId};
use ignite_core::protocol::emergency::EmergencyScope;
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
    let settings = fleet_settings::settings(conn)?;
    let stuck = fleet_settings::storage_stuck_map(conn)?;
    let cutoff = now.plus_seconds(-ROUND_REPORT_SECONDS).to_string();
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
            return Ok(true);
        }
    }
    Ok(false)
}

fn progressing(conn: &Connection, now: Timestamp) -> Result<bool> {
    let Some(tip) =
        tips::candidate(conn)?.filter(|tip| !tip.retry_on_new_tip && tip.fallback.is_none())
    else {
        return Ok(false);
    };
    if !pending_without_failure(conn, &tip.commit)?
        || !candidate_has_active_round(conn, &tip.commit, now)?
    {
        return Ok(false);
    }
    Ok(regression_stalls::open(conn, now)?.is_empty())
}

fn pending_without_failure(conn: &Connection, commit: &Commit) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (
           SELECT 1 FROM tips WHERE commit_sha = ?1 AND state IN ('seen', 'verifying')
             AND observed_failures IS NULL AND failure IS NULL
         ) AND NOT EXISTS (
           SELECT 1 FROM tickets WHERE status != 'closed'
             AND json_extract(metadata, '$.' || ?2 || '.commit') = ?1
         )",
        params![commit.as_str(), WAIT_SCOPE_KEY],
        |row| row.get(0),
    )?)
}
