//! The `checks`, `check_areas`, `check_days` and `check_states` tables, from the hub's `checks`,
//! `check_costs`, `check_stats`, `check_run_days` and `check_state_changes`.
//!
//! - Every check the hub knows is in the snapshot. Its state at the warm-up's start is its state
//!   now with every later state change undone, newest first.
//! - The hub keeps no platform per check; a family's platforms are in its manifest, which the
//!   `manifests` table holds. `platform` is left empty.
//! - A check with no recorded cost has no median and the unit `cpu_s`.
//! - `protected` follows `[rules] protected` of the configuration at the window's end.
//! - `check_stats` is the record as it is at extraction, not at the warm-up's start: the hub
//!   keeps no history of it, so failures from the window, and from after it, count toward the
//!   scores the simulator works out. This is a known limit of every replay of the gate.
//! - `check_run_days` began on 2026-12-10, so a window before then has no days.

use std::collections::{BTreeMap, HashMap};

use ignite_core::config::Config;
use rusqlite::params;

use crate::snapshot::{Check, CheckArea, CheckDay, CheckState, SnapshotError};

use super::{Source, time};

pub(super) fn checks(src: &Source<'_>, config: &Config) -> Result<Vec<Check>, SnapshotError> {
    let (warm, _) = src.bounds();
    let undone = src.all(
        "SELECT check_name, previous FROM check_state_changes WHERE at >= ?1 ORDER BY id DESC",
        [warm],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    // Undone newest first, so the last write for a check is its earliest change's `previous`.
    let mut at_start: HashMap<String, String> = HashMap::new();
    for (check, previous) in undone {
        at_start.insert(check, previous);
    }
    let rows = src.all(
        "SELECT c.name, c.family, c.kind, c.state, k.median, k.unit
         FROM checks c LEFT JOIN check_costs k ON k.check_name = c.name ORDER BY c.name",
        [],
        |r| {
            Ok(Check {
                name: r.get(0)?,
                family: r.get(1)?,
                kind: r.get(2)?,
                platform: None,
                state: r.get(3)?,
                median_cost: r.get(4)?,
                unit: r
                    .get::<_, Option<String>>(5)?
                    .unwrap_or_else(|| "cpu_s".to_owned()),
                protected: false,
            })
        },
    )?;
    Ok(rows
        .into_iter()
        .map(|mut check| {
            if let Some(state) = at_start.remove(&check.name) {
                check.state = state;
            }
            check.protected = config.rules.is_protected(&check.name);
            check
        })
        .collect())
}

pub(super) fn states(src: &Source<'_>) -> Result<Vec<CheckState>, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT check_name, state, previous, at FROM check_state_changes
         WHERE at >= ?1 AND at < ?2 ORDER BY id",
        params![warm, to],
        |r| {
            Ok((
                r.get::<_, String>(3)?,
                CheckState {
                    check_name: r.get(0)?,
                    state: r.get(1)?,
                    previous: r.get(2)?,
                    at: ignite_core::time::Timestamp::EPOCH,
                },
            ))
        },
    )?;
    rows.into_iter()
        .map(|(at, mut row)| {
            row.at = time(&at)?;
            Ok(row)
        })
        .collect()
}

pub(super) fn days(src: &Source<'_>) -> Result<Vec<CheckDay>, SnapshotError> {
    // The rows are whole UTC days, so the first and last day count whole though the window
    // starts and ends within them.
    let (first, last) = (src.args.warmup_from.day(), src.args.to.day());
    src.all(
        "SELECT day, check_name, stage, runs, failures, cpu_s FROM check_run_days
         WHERE day >= ?1 AND day <= ?2 ORDER BY day, check_name, stage",
        params![first, last],
        |r| {
            Ok(CheckDay {
                day: r.get(0)?,
                check_name: r.get(1)?,
                stage: r.get(2)?,
                runs: r.get(3)?,
                failures: r.get(4)?,
                cpu_s: r.get(5)?,
            })
        },
    )
}

/// One check's rows, by area: runs and failures.
type Areas = Vec<(String, u32, u32)>;

pub(super) fn areas(src: &Source<'_>, checks: &[Check]) -> Result<Vec<CheckArea>, SnapshotError> {
    let family: HashMap<&str, &str> = checks
        .iter()
        .map(|c| (c.name.as_str(), c.family.as_str()))
        .collect();
    let family_of = |name: &str| -> String {
        family
            .get(name)
            .map_or_else(|| name.split(':').next().unwrap_or_default(), |f| *f)
            .to_owned()
    };
    let mut failed: Vec<CheckArea> = Vec::new();
    // By family and area: runs, and the number of never-failed checks.
    let mut never: BTreeMap<(String, String), (u32, u32)> = BTreeMap::new();
    let mut flush = |name: &str, rows: &mut Areas| {
        let family = family_of(name);
        if rows.iter().any(|(_, _, failures)| *failures > 0) {
            failed.extend(rows.drain(..).map(|(area, runs, failures)| CheckArea {
                check_name: Some(name.to_owned()),
                family: family.clone(),
                area,
                runs,
                failures,
                checks: 1,
            }));
        } else {
            for (area, runs, _) in rows.drain(..) {
                let sums = never.entry((family.clone(), area)).or_default();
                sums.0 += runs;
                sums.1 += 1;
            }
        }
    };
    // One pass in the primary key's order, so that each check's rows come together.
    let mut stmt = src.conn.prepare(
        "SELECT check_name, area, runs, failures FROM check_stats ORDER BY check_name, area",
    )?;
    let mut cursor = stmt.query([])?;
    let mut current = String::new();
    let mut rows: Areas = Vec::new();
    while let Some(r) = cursor.next()? {
        let name: String = r.get(0)?;
        if name != current {
            if !rows.is_empty() {
                flush(&current, &mut rows);
            }
            current = name;
        }
        rows.push((r.get(1)?, r.get(2)?, r.get(3)?));
    }
    if !rows.is_empty() {
        flush(&current, &mut rows);
    }
    failed.extend(
        never
            .into_iter()
            .map(|((family, area), (runs, checks))| CheckArea {
                check_name: None,
                family,
                area,
                runs,
                failures: 0,
                checks,
            }),
    );
    Ok(failed)
}
