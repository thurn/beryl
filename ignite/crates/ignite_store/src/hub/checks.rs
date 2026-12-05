//! Checks: their state, their record of runs and failures by area, and their costs.

use std::collections::HashMap;

use rusqlite::{Connection, TransactionBehavior, params};

use ignite_core::ids::CheckName;
use ignite_core::protocol::hub::{
    AreaStats, CheckState, CheckStats, CheckStatsPage, CheckStatsReply, FlakyEvidence, FlakyReport,
};
use ignite_core::score;
use ignite_core::time::Timestamp;

use crate::hub::results::parse;
use crate::hub::rows;
use crate::{Result, StoreError};

/// How many costs a check keeps.
const COSTS_KEPT: usize = 20;

pub(crate) fn state_text(state: CheckState) -> &'static str {
    match state {
        CheckState::On => "on",
        CheckState::Off => "off",
        CheckState::Uncached => "uncached",
    }
}

pub(crate) fn state_from(text: &str) -> Result<CheckState> {
    match text {
        "on" => Ok(CheckState::On),
        "off" => Ok(CheckState::Off),
        "uncached" => Ok(CheckState::Uncached),
        other => Err(StoreError::Invalid(format!("stored check state {other:?}"))),
    }
}

/// Adds or updates the checks a family lists. An existing check keeps its state, so listing a
/// family again never switches back on a check that was switched off.
pub fn upsert(conn: &mut Connection, checks: &[rows::Check]) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO checks (name, family, kind, state, check_group)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(name) DO UPDATE SET
               family = excluded.family, kind = excluded.kind, check_group = excluded.check_group",
        )?;
        for check in checks {
            insert.execute(params![
                check.name,
                check.family,
                check.kind,
                check.state,
                check.check_group
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Registers a check no family has listed, as an `on` regression check of the family named by
/// the part of its name before the first colon. A check already registered is left as it is.
/// A check first listed under Ignite has no row until its first result or state change, so
/// every reader of `checks` (flaky and stuck upkeep, catches, the tips page) would miss it.
pub fn register(conn: &Connection, check: &str) -> Result<()> {
    let family = check.split_once(':').map_or("", |(family, _)| family);
    conn.execute(
        "INSERT OR IGNORE INTO checks (name, family, kind, state, check_group)
         VALUES (?1, ?2, 'regression', 'on', ?2)",
        params![check, family],
    )?;
    Ok(())
}

/// Sets a check's state, registering the check first when it has no row.
pub fn set_state(conn: &Connection, check: &str, state: CheckState) -> Result<()> {
    register(conn, check)?;
    conn.execute(
        "UPDATE checks SET state = ?2 WHERE name = ?1",
        params![check, state_text(state)],
    )?;
    Ok(())
}

/// Counts one run (and maybe a failure) after a change to each of `areas`.
pub fn count_run(conn: &mut Connection, check: &str, areas: &[String], failed: bool) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    {
        let mut count = tx.prepare_cached(
            "INSERT INTO check_stats (check_name, area, runs, failures) VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(check_name, area) DO UPDATE SET
               runs = runs + 1, failures = failures + excluded.failures",
        )?;
        for area in areas {
            count.execute(params![check, area, i64::from(failed)])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub(crate) fn median(values: &[f64]) -> Option<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    match sorted.len() {
        0 => None,
        n if n % 2 == 1 => Some(sorted[middle]),
        _ => Some(f64::midpoint(sorted[middle - 1], sorted[middle])),
    }
}

/// Adds a cost, keeping the last 20 and their median. When `unit` differs from the unit of the
/// costs kept, those costs are in another measure and are dropped.
pub fn add_cost(conn: &Connection, check: &str, cost: f64, unit: &str) -> Result<()> {
    let existing: Option<(String, String)> = {
        let mut select =
            conn.prepare_cached("SELECT costs, unit FROM check_costs WHERE check_name = ?1")?;
        let mut rows = select.query(params![check])?;
        match rows.next()? {
            Some(row) => Some((row.get(0)?, row.get(1)?)),
            None => None,
        }
    };
    let mut costs: Vec<f64> = match existing {
        Some((json, kept_unit)) if kept_unit == unit => serde_json::from_str(&json)
            .map_err(|error| StoreError::Invalid(format!("stored costs of {check}: {error}")))?,
        _ => Vec::new(),
    };
    costs.push(cost);
    if costs.len() > COSTS_KEPT {
        costs.drain(..costs.len() - COSTS_KEPT);
    }
    let json = serde_json::to_string(&costs).expect("numbers serialize");
    conn.execute(
        "INSERT INTO check_costs (check_name, costs, median, unit) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(check_name) DO UPDATE SET
           costs = excluded.costs, median = excluded.median, unit = excluded.unit",
        params![check, json, median(&costs), unit],
    )?;
    Ok(())
}

/// How many of a family's newest commands [`startup`] fits its estimate to.
const STARTUP_RUNS: i64 = 200;

/// What starting one of a family's commands costs, estimated by [`score::startup`] from its
/// newest commands that stored a result, in each unit they were measured in.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Startup {
    /// Billions of instructions, from the commands whose machine counted them.
    pub billions: Option<f64>,
    pub cpu_s: Option<f64>,
}

impl Startup {
    /// The start-up in `unit`, `instructions` (billions) or `cpu_s`.
    pub fn in_unit(&self, unit: &str) -> Option<f64> {
        if unit == "cpu_s" {
            self.cpu_s
        } else {
            self.billions
        }
    }
}

/// `family`'s start-up as upkeep last measured it ([`super::startups`]), or measured now for a
/// family it has not measured yet.
pub fn startup(conn: &Connection, family: &str) -> Result<Startup> {
    match super::startups::stored(conn, family)? {
        Some(startup) => Ok(startup),
        None => measure_startup(conn, family),
    }
}

/// Estimates `family`'s start-up from its newest commands. A command's size is the number of
/// results in the cache that name its record, which undercounts a command whose results a later
/// run replaced; the estimate's bound by the cheap commands' cost keeps that from inflating it.
/// The results are found by the family prefix of their check names, which the primary key
/// orders, so only the family's own results are read.
pub fn measure_startup(conn: &Connection, family: &str) -> Result<Startup> {
    let mut select = conn.prepare_cached(
        "SELECT r.instructions, r.cpu_s, r.wall_s, n.checks FROM records r
         JOIN (SELECT record, count(*) AS checks FROM results
               WHERE check_name > ?1 || ':' AND check_name < ?1 || ';'
               GROUP BY record) n ON n.record = r.id
         WHERE r.family = ?1
         ORDER BY r.id DESC LIMIT ?2",
    )?;
    let runs = select
        .query_map(params![family, STARTUP_RUNS], |row| {
            Ok((
                row.get::<_, Option<f64>>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let size = |checks: i64| u32::try_from(checks).unwrap_or(u32::MAX);
    let billions: Vec<(u32, f64)> = runs
        .iter()
        .filter_map(|(instructions, cpu_s, wall_s, checks)| {
            let cost = score::effective_cost_billions((*instructions)? / 1e9, *cpu_s, *wall_s, 1);
            Some((size(*checks), cost))
        })
        .collect();
    let cpu_s: Vec<(u32, f64)> = runs
        .iter()
        .map(|(_, cpu_s, wall_s, checks)| {
            (
                size(*checks),
                score::effective_cost_cpu_s(*cpu_s, *wall_s, 1),
            )
        })
        .collect();
    Ok(Startup {
        billions: score::startup(&billions),
        cpu_s: score::startup(&cpu_s),
    })
}

/// The least part of a share that taking the start-up out leaves. The oracle family's start-up
/// is about 12 times what its 50 checks add, so a share loses up to about 92 percent of itself.
const LEAST_SHARE_LEFT: f64 = 0.05;

/// A check's share of a command with the family's start-up taken out: `share - start-up /
/// shared_by`, where `shared_by` checks shared the start-up. Never less than
/// [`LEAST_SHARE_LEFT`] of the share, so that a command cheaper than the start-up estimate (one
/// of the cheapest tenth, see [`score::startup`]) cannot make its checks look free; the share
/// as it is when the start-up or `shared_by` is unknown.
pub fn without_startup(share: f64, startup: Option<f64>, shared_by: u32) -> f64 {
    match startup {
        Some(startup) if shared_by > 0 => {
            (share - startup / f64::from(shared_by)).max(share * LEAST_SHARE_LEFT)
        }
        _ => share,
    }
}

/// The families that hold regression checks, in name order.
pub fn regression_families(conn: &Connection) -> Result<Vec<String>> {
    let mut select = conn
        .prepare("SELECT DISTINCT family FROM checks WHERE kind = 'regression' ORDER BY family")?;
    let families = select
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(families)
}

/// Every check of `family` with its state, area counts and median cost, and the family's
/// failure rate over all those counts (zero before any run).
///
/// A check is one of the family's when the `checks` table names it, or when a cost or an area
/// count is recorded under a name with the family's prefix (`<family>:`). Only the import of
/// the old systems' history and the flaky switch write `checks`, so a family first listed under
/// Ignite has its record only in `check_costs` and `check_stats`. Reading `checks` alone made
/// every such check look never run to the gate, which then planned it as certain to fail at a
/// cost of one billion instructions: two `allocations` checks that cost 3,041 billion were
/// chosen within a budget of 470. A check `checks` does not name is on.
pub fn stats(conn: &Connection, family: &str) -> Result<CheckStatsReply> {
    stats_for(conn, family, None)
}

/// Like [`stats`], but keeps only per-area counts whose area is in `filter` when `filter` is
/// `Some`. Passing an empty filter (or only empty strings) returns each check's state and cost
/// with empty `areas`, avoiding both per-row allocations and megabytes of JSON for families with
/// thousands of checks while still computing the family's overall `runs` and `family_rate`.
pub fn stats_for(
    conn: &Connection,
    family: &str,
    filter: Option<&[&str]>,
) -> Result<CheckStatsReply> {
    Ok(stats_range(conn, family, filter, None, None)?.reply)
}

/// A page of names strictly after `after`, with area counts for those checks and the same
/// family-wide totals as the unpaged reply.
pub fn stats_page(
    conn: &Connection,
    family: &str,
    filter: Option<&[&str]>,
    after: Option<&CheckName>,
    limit: usize,
) -> Result<CheckStatsPage> {
    stats_range(conn, family, filter, after, Some(limit))
}

fn stats_range(
    conn: &Connection,
    family: &str,
    filter: Option<&[&str]>,
    after: Option<&CheckName>,
    limit: Option<usize>,
) -> Result<CheckStatsPage> {
    let mut select = conn.prepare(
        "WITH names AS (
           SELECT name FROM checks WHERE family = ?1 AND name > ?2
           UNION SELECT check_name FROM check_costs
             WHERE check_name > MAX(?2, ?1 || ':') AND check_name < ?1 || ';'
           UNION SELECT check_name FROM check_stats
             WHERE check_name > MAX(?2, ?1 || ':') AND check_name < ?1 || ';'
           ORDER BY 1 LIMIT ?3)
         SELECT n.name, COALESCE(c.state, 'on'), k.median, k.unit FROM names n
         LEFT JOIN checks c ON c.name = n.name
         LEFT JOIN check_costs k ON k.check_name = n.name
         ORDER BY n.name",
    )?;
    let fetch = limit.map_or(-1, |limit| limit as i64 + 1);
    let mut listed = select
        .query_map(
            params![family, after.map_or("", CheckName::as_str), fetch],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<f64>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = limit.is_some_and(|limit| listed.len() > limit);
    if has_more {
        listed.pop();
    }

    let (runs, failures) = conn.query_row(
        "SELECT COALESCE(SUM(runs), 0), COALESCE(SUM(failures), 0)
         FROM check_stats WHERE check_name > ?1 || ':' AND check_name < ?1 || ';'",
        params![family],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    )?;
    let mut areas_by_check = match (listed.first(), listed.last()) {
        (Some(first), Some(last)) => family_areas(conn, family, filter, &first.0, &last.0)?,
        _ => HashMap::new(),
    };
    let mut checks = Vec::with_capacity(listed.len());
    for (name, state, median_cost, unit) in listed {
        let areas = areas_by_check.remove(&name).unwrap_or_default();
        checks.push(CheckStats {
            check: parse("check name", &name)?,
            family: family.to_owned(),
            state: state_from(&state)?,
            areas,
            median_cost,
            unit: unit.unwrap_or_default(),
        });
    }
    let family_rate = if runs <= 0 {
        0.0
    } else {
        failures.max(0) as f64 / runs as f64
    };
    let startup = startup(conn, family)?;
    let next_after = checks
        .last()
        .filter(|_| has_more)
        .map(|row| row.check.clone());
    Ok(CheckStatsPage {
        reply: CheckStatsReply {
            family: family.to_owned(),
            family_rate,
            runs: Some(runs.max(0) as u64),
            checks,
            startup_billions: startup.billions,
            startup_cpu_s: startup.cpu_s,
        },
        next_after,
    })
}

/// Reads the requested checks' area counts in one range scan.
fn family_areas(
    conn: &Connection,
    family: &str,
    filter: Option<&[&str]>,
    first: &str,
    last: &str,
) -> Result<HashMap<String, Vec<AreaStats>>> {
    if filter.is_some_and(|areas| areas.iter().all(|a| a.is_empty())) {
        return Ok(HashMap::new());
    }
    let mut select = conn.prepare(
        "SELECT check_name, area, runs, failures
         FROM check_stats
         WHERE check_name >= ?2 AND check_name <= ?3
           AND check_name > ?1 || ':' AND check_name < ?1 || ';'
         ORDER BY check_name, area",
    )?;
    let mut rows = select.query(params![family, first, last])?;
    let mut by_check: HashMap<String, Vec<AreaStats>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let area: String = row.get(1)?;
        if filter.is_none_or(|wanted| wanted.contains(&area.as_str())) {
            let check_name: String = row.get(0)?;
            by_check.entry(check_name).or_default().push(AreaStats {
                area,
                runs: row.get(2)?,
                failures: row.get(3)?,
            });
        }
    }
    Ok(by_check)
}

/// When this many different checks flaked in one command run, or failed on its first try, the
/// cause is the machine or its build, such as a full disk or a stuck browser page, and none of
/// those records counts toward switching a check off.
pub const MACHINE_FAULT_CHECKS: i64 = 3;

/// The SQL condition on a group of a command's `flaky` rows (grouped by `command`) for the command
/// to be a fault of the machine: [`MACHINE_FAULT_CHECKS`] or more checks flaked in it, or that
/// many failed on its first try even if fewer passed on retry.
pub fn machine_fault_having() -> String {
    format!(
        "COUNT(DISTINCT check_name) >= {MACHINE_FAULT_CHECKS} \
         OR MAX(failed_in_command) >= {MACHINE_FAULT_CHECKS}"
    )
}

/// The SQL condition on a `flaky` row for it to count toward switching its check off. Only
/// reports with a command ID can tell a check flake from a batch on a faulty machine. Imported
/// verdicts and other reports without that ID remain available as history.
pub fn counting_flaky() -> String {
    format!(
        "filed IS NULL AND command != '' AND {}",
        not_machine_fault()
    )
}

/// The SQL condition on a `flaky` row for it to be about its own check rather than about the
/// machine: its failed try was not interrupted by a signal or a cancellation, and it is not
/// from a command that [`machine_fault_having`] blames on the machine. Interrupted rows take no
/// part in that judgement either.
pub fn not_machine_fault() -> String {
    format!(
        "interrupted = 0 AND (command = '' OR command NOT IN (
           SELECT command FROM flaky WHERE command != '' AND interrupted = 0
           GROUP BY command HAVING {}))",
        machine_fault_having()
    )
}

/// Records that `check` failed and then passed on the same input hash at `report.commit`.
/// Reporting the same (check, hash, commit) again changes nothing.
pub fn record_flaky(conn: &Connection, report: &FlakyReport, now: Timestamp) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO flaky (check_name, hash, commit_sha, machine, at, always, command,
                                      output, interrupted, failed_in_command)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            report.check.as_str(),
            report.hash.as_str(),
            report.commit.as_str(),
            report.machine.as_str(),
            now.to_string(),
            report.always,
            report.command,
            report.output,
            report.interrupted,
            report.failed_in_command,
        ],
    )?;
    Ok(())
}

/// The unacknowledged check failures, excluding machine faults and switched-off checks.
pub fn pending_flakes(conn: &Connection) -> Result<Vec<FlakyEvidence>> {
    flaky_evidence(
        conn,
        &format!(
            "{} AND check_name IN (SELECT name FROM checks WHERE state != 'off')",
            counting_flaky()
        ),
        [],
    )
}

/// A short text that changes whenever [`pending_flakes`] or the machine-fault scan could give a
/// different answer: it holds the number and newest report time of the flaky records without a
/// ticket, the number of checks and the names of those switched off. It reads only indexes,
/// never the saved outputs, so a caller can skip the scans while it is unchanged.
///
/// `flaky` has no rowid, so the newest report time and the count stand in for a highest row.
pub fn pending_flakes_mark(conn: &Connection) -> Result<String> {
    let (count, newest, checks, off): (i64, String, i64, String) = conn.query_row(
        "SELECT (SELECT count(*) FROM flaky WHERE filed IS NULL),
                (SELECT coalesce(max(at), '') FROM flaky WHERE filed IS NULL),
                (SELECT count(*) FROM checks),
                (SELECT coalesce(group_concat(name, ','), '')
                 FROM (SELECT name FROM checks WHERE state = 'off' ORDER BY name))",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    Ok(format!("{count}|{newest}|{checks}|{off}"))
}

/// Every saved flake from one command, in time order.
pub fn command_flakes(conn: &Connection, command: &str) -> Result<Vec<FlakyEvidence>> {
    flaky_evidence(conn, "command = ?1", [command])
}

/// The full saved evidence for a ticket, including reports filed by older hubs.
pub fn filed_flakes(conn: &Connection, ticket: &str) -> Result<Vec<FlakyEvidence>> {
    flaky_evidence(conn, "filed = ?1", [ticket])
}

fn flaky_evidence(
    conn: &Connection,
    condition: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<FlakyEvidence>> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT check_name, hash, commit_sha, machine, at, always, command, output, interrupted,
                failed_in_command
         FROM flaky WHERE {condition} ORDER BY at, check_name, commit_sha, hash"
    ))?;
    let rows = query.query_map(args, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get(5)?,
            row.get(6)?,
            row.get(7)?,
            row.get(8)?,
            row.get(9)?,
        ))
    })?;
    rows.map(|row| {
        let (check, hash, commit, machine, at, always, command, output, interrupted, failed) = row?;
        Ok(FlakyEvidence {
            check,
            hash,
            commit,
            machine,
            at: parse("time", &at)?,
            always,
            command,
            output,
            interrupted,
            failed_in_command: failed,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub;

    fn check(name: &str, family: &str) -> rows::Check {
        rows::Check {
            name: name.to_owned(),
            family: family.to_owned(),
            kind: "regression".to_owned(),
            state: "on".to_owned(),
            check_group: "group".to_owned(),
        }
    }

    #[test]
    fn statistics_add_up_over_batches_and_the_family_rate_follows() {
        let mut conn = hub::open_in_memory().unwrap();
        upsert(
            &mut conn,
            &[
                check("rust:a", "rust"),
                check("rust:b", "rust"),
                check("ui:c", "ui"),
            ],
        )
        .unwrap();
        let areas = vec!["crates/x".to_owned(), "crates/y".to_owned()];
        count_run(&mut conn, "rust:a", &areas, false).unwrap();
        count_run(&mut conn, "rust:a", &areas[..1], true).unwrap();
        count_run(&mut conn, "rust:a", &areas[..1], false).unwrap();
        count_run(&mut conn, "rust:b", &areas[1..], false).unwrap();
        count_run(&mut conn, "ui:c", &areas[..1], true).unwrap();

        let reply = stats(&conn, "rust").unwrap();
        assert_eq!(reply.family, "rust");
        assert_eq!(reply.checks.len(), 2);
        let a = &reply.checks[0];
        assert_eq!(a.check.as_str(), "rust:a");
        assert_eq!(
            a.areas,
            vec![
                AreaStats {
                    area: "crates/x".to_owned(),
                    runs: 3,
                    failures: 1
                },
                AreaStats {
                    area: "crates/y".to_owned(),
                    runs: 1,
                    failures: 0
                },
            ]
        );
        // 5 counted runs in the family, 1 failure; the other family's failure is not counted.
        assert!((reply.family_rate - 0.2).abs() < 1e-9);
        assert!(stats(&conn, "none").unwrap().checks.is_empty());
        assert!(stats(&conn, "none").unwrap().family_rate.abs() < 1e-9);
    }

    #[test]
    fn listing_a_family_again_keeps_a_check_switched_off() {
        let mut conn = hub::open_in_memory().unwrap();
        upsert(&mut conn, &[check("rust:a", "rust")]).unwrap();
        set_state(&conn, "rust:a", CheckState::Off).unwrap();
        let mut moved = check("rust:a", "rust");
        moved.check_group = "other".to_owned();
        upsert(&mut conn, &[moved]).unwrap();
        let reply = stats(&conn, "rust").unwrap();
        assert_eq!(reply.checks[0].state, CheckState::Off);
        let group: String = conn
            .query_row("SELECT check_group FROM checks", [], |row| row.get(0))
            .unwrap();
        assert_eq!(group, "other");
        set_state(&conn, "rust:a", CheckState::Uncached).unwrap();
        assert_eq!(
            stats(&conn, "rust").unwrap().checks[0].state,
            CheckState::Uncached
        );
    }

    /// Stores a command of `family` that cost `billions` and stored `checks` results.
    fn command(conn: &Connection, family: &str, id: i64, checks: u32, billions: f64) {
        conn.execute(
            "INSERT INTO records (id, machine, verb, class, family, queued_s, wall_s, cpu_s,
                                  instructions, peak_mb, ignite, at)
             VALUES (?1, 'm-1', 'tip', 'tip', ?2, 0, 1, ?3, ?4, 0, 'x', '2026-11-01T00:00:00Z')",
            params![id, family, billions / 17.0, billions * 1e9],
        )
        .unwrap();
        for n in 0..checks {
            conn.execute(
                "INSERT INTO results (check_name, hash, platform, outcome, machine, record, at,
                                      last_lookup)
                 VALUES (?1, ?2, '', 'pass', 'm-1', ?3, 'x', 'x')",
                params![format!("{family}:c{n}"), format!("{id}"), id],
            )
            .unwrap();
        }
    }

    /// The oracle family's commands each start two Java programs: about 720 billion
    /// instructions before the first scenario, then about 1.2 billion a scenario.
    #[test]
    fn a_family_start_up_is_estimated_from_commands_of_several_sizes() {
        let conn = hub::open_in_memory().unwrap();
        for (id, checks) in [(1, 30), (2, 50), (3, 30), (4, 50), (5, 40), (6, 50)] {
            command(&conn, "oracle", id, checks, 720.0 + 1.2 * f64::from(checks));
        }
        // Another family whose name starts the same is not counted.
        command(&conn, "oracle-generated", 7, 3, 1.0);
        let startup = startup(&conn, "oracle").unwrap();
        let billions = startup.billions.unwrap();
        assert!((billions - 720.0).abs() < 1e-6, "{billions}");
        assert!((startup.cpu_s.unwrap() - 720.0 / 17.0).abs() < 1e-6);
        assert_eq!(startup.in_unit("instructions"), startup.billions);

        let reply = stats(&conn, "oracle").unwrap();
        assert_eq!(reply.startup_billions, startup.billions);
        assert_eq!(stats(&conn, "rust").unwrap().startup_billions, None);
    }

    #[test]
    fn a_share_without_its_start_up_keeps_a_twentieth_of_itself() {
        // 50 checks shared a command that cost 780: 720 to start and 1.2 a check.
        assert!((without_startup(15.6, Some(720.0), 50) - 1.2).abs() < 1e-9);
        assert!((without_startup(15.6, Some(2000.0), 50) - 0.78).abs() < 1e-9);
        assert!((without_startup(15.6, None, 50) - 15.6).abs() < 1e-9);
        assert!((without_startup(15.6, Some(720.0), 0) - 15.6).abs() < 1e-9);
    }

    #[test]
    fn costs_keep_the_last_twenty_and_their_median() {
        let mut conn = hub::open_in_memory().unwrap();
        upsert(&mut conn, &[check("rust:a", "rust")]).unwrap();
        for cost in 1..=3 {
            add_cost(&conn, "rust:a", f64::from(cost), "cpu_s").unwrap();
        }
        assert_eq!(
            stats(&conn, "rust").unwrap().checks[0].median_cost,
            Some(2.0)
        );
        add_cost(&conn, "rust:a", 10.0, "cpu_s").unwrap();
        // 1, 2, 3, 10: the median is between 2 and 3.
        assert_eq!(
            stats(&conn, "rust").unwrap().checks[0].median_cost,
            Some(2.5)
        );
        for cost in 100..120 {
            add_cost(&conn, "rust:a", f64::from(cost), "cpu_s").unwrap();
        }
        let json: String = conn
            .query_row("SELECT costs FROM check_costs", [], |row| row.get(0))
            .unwrap();
        let kept: Vec<f64> = serde_json::from_str(&json).unwrap();
        assert_eq!(kept.len(), 20);
        assert!((kept[0] - 100.0).abs() < 1e-9);
        let reply = stats(&conn, "rust").unwrap();
        assert_eq!(reply.checks[0].median_cost, Some(109.5));
        assert_eq!(reply.checks[0].unit, "cpu_s");
    }

    #[test]
    fn a_new_unit_starts_the_costs_over() {
        let mut conn = hub::open_in_memory().unwrap();
        upsert(&mut conn, &[check("rust:a", "rust")]).unwrap();
        add_cost(&conn, "rust:a", 50.0, "cpu_s").unwrap();
        add_cost(&conn, "rust:a", 2.0, "instructions").unwrap();
        let reply = stats(&conn, "rust").unwrap();
        assert_eq!(reply.checks[0].median_cost, Some(2.0));
        assert_eq!(reply.checks[0].unit, "instructions");
    }

    #[test]
    fn a_check_only_its_runs_and_costs_name_is_in_its_family() {
        // Results of a family first listed under Ignite record costs and area counts, but no
        // row in `checks`.
        let mut conn = hub::open_in_memory().unwrap();
        add_cost(&conn, "alloc:a", 1500.0, "instructions").unwrap();
        count_run(&mut conn, "alloc:a", &["crates/x".to_owned()], false).unwrap();
        count_run(&mut conn, "alloc:b", &["crates/x".to_owned()], true).unwrap();
        // Another family whose name starts the same is not counted.
        add_cost(&conn, "alloc-x:c", 1.0, "instructions").unwrap();
        let reply = stats(&conn, "alloc").unwrap();
        let names: Vec<&str> = reply.checks.iter().map(|c| c.check.as_str()).collect();
        assert_eq!(names, ["alloc:a", "alloc:b"]);
        assert_eq!(reply.checks[0].median_cost, Some(1500.0));
        assert_eq!(reply.checks[0].unit, "instructions");
        assert_eq!(reply.checks[0].state, CheckState::On);
        assert_eq!(reply.checks[1].median_cost, None);
        assert!((reply.family_rate - 0.5).abs() < 1e-9);
    }
}
