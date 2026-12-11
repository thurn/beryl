//! The `commands`, `failures` and `builds` tables, from the hub's `records`, `results`,
//! `flaky`, `checks` and `compile_units`.
//!
//! - A command is a record made in the window that names a session or a ticket, or whose verb
//!   is `tip`, `landing-attribution`, `wait`, `cached` or `build`. The rest (disk samples,
//!   cleaning, audits and seeding when no ticket asked) are the machine's own upkeep.
//! - A record is written when its command ends, so a command's start is its record's time less
//!   its wall time, and can fall before the warm-up.
//! - Failures come from the result cache, which keeps one row per check, input hash and platform:
//!   when a later run of the same inputs passed, the earlier failure's row was replaced and is
//!   lost. The cache also forgets rows nobody has looked up for a while; on 2026-12-11 its oldest
//!   row was from 2026-12-03 17:18 PT, so a window starting earlier has no failures before then.
//! - A failure is flaky when the hub's `flaky` table holds its check and input hash: Ignite
//!   writes a row there when the immediate rerun of a failed check passed.
//! - A check's family is the family the hub's `checks` table gives it, else the part of its
//!   name before the first `:`.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{OptionalExtension, params};

use crate::snapshot::{Build, Command, Failure, SnapshotError};

use super::{Source, time};

/// The verbs whose records are commands even with no session or ticket.
const SHARED_VERBS: &str = "'tip', 'landing-attribution', 'wait', 'cached', 'build'";

pub(super) fn commands(src: &Source<'_>) -> Result<Vec<Command>, SnapshotError> {
    let (warm, to) = src.bounds();
    let sql = format!(
        "SELECT id, machine, ticket, session, tree, verb, class, family, queued_s, wall_s, cpu_s,
                instructions, peak_mb, outcome, commit_sha, at
         FROM records
         WHERE at >= ?1 AND at < ?2
           AND (session IS NOT NULL OR ticket IS NOT NULL OR verb IN ({SHARED_VERBS}))
         ORDER BY id"
    );
    let rows = src.all(&sql, params![warm, to], |r| {
        Ok((
            Command {
                id: r.get(0)?,
                machine: r.get(1)?,
                ticket: r.get(2)?,
                session: r.get(3)?,
                tree: r.get(4)?,
                verb: r.get(5)?,
                class: r.get(6)?,
                family: r.get(7)?,
                started: ignite_core::time::Timestamp::EPOCH,
                queued_s: r.get(8)?,
                wall_s: r.get(9)?,
                cpu_s: r.get(10)?,
                instructions: r.get(11)?,
                peak_mb: r.get(12)?,
                outcome: r.get(13)?,
                commit_sha: r.get(14)?,
            },
            r.get::<_, String>(15)?,
        ))
    })?;
    rows.into_iter()
        .map(|(mut command, at)| {
            command.started = time(&at)?.plus_seconds(-command.wall_s);
            command.machine = src.name(&command.machine);
            Ok(command)
        })
        .collect()
}

/// The lowest and highest command id, which bound the record ids other tables are read by.
fn ids(commands: &[Command]) -> Option<(i64, i64)> {
    let low = commands.iter().map(|c| c.id).min()?;
    let high = commands.iter().map(|c| c.id).max()?;
    Some((low, high))
}

pub(super) fn failures(
    src: &Source<'_>,
    commands: &[Command],
) -> Result<Vec<Failure>, SnapshotError> {
    let Some((low, high)) = ids(commands) else {
        return Ok(Vec::new());
    };
    let known: BTreeSet<i64> = commands.iter().map(|c| c.id).collect();
    let failed = src.all(
        "SELECT record, check_name, hash, platform FROM results
         WHERE outcome = 'fail' AND record BETWEEN ?1 AND ?2",
        params![low, high],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        },
    )?;
    let mut family = src
        .conn
        .prepare("SELECT family FROM checks WHERE name = ?1")?;
    let mut flaky = src
        .conn
        .prepare("SELECT 1 FROM flaky WHERE check_name = ?1 AND hash = ?2 LIMIT 1")?;
    let mut rows = Vec::new();
    for (record, check, hash, platform) in failed {
        if !known.contains(&record) {
            continue;
        }
        let family = family
            .query_row([&check], |r| r.get::<_, String>(0))
            .optional()?
            .unwrap_or_else(|| check.split(':').next().unwrap_or_default().to_owned());
        let flaky = flaky
            .query_row([&check, &hash], |_| Ok(()))
            .optional()?
            .is_some();
        rows.push(Failure {
            command: record,
            check_name: check,
            family,
            platform: Some(platform).filter(|p| !p.is_empty()),
            flaky,
        });
    }
    rows.sort_by(|a, b| (a.command, &a.check_name).cmp(&(b.command, &b.check_name)));
    Ok(rows)
}

pub(super) fn builds(src: &Source<'_>, commands: &[Command]) -> Result<Vec<Build>, SnapshotError> {
    let Some((low, high)) = ids(commands) else {
        return Ok(Vec::new());
    };
    let wanted: BTreeSet<i64> = commands
        .iter()
        .filter(|c| c.verb == "build")
        .map(|c| c.id)
        .collect();
    let rows = src.all(
        "SELECT record, count(*), sum(rebuilt != 0),
                sum(CASE WHEN rebuilt != 0 THEN cpu_s ELSE 0 END), sum(cpu_s)
         FROM compile_units WHERE record BETWEEN ?1 AND ?2 GROUP BY record ORDER BY record",
        params![low, high],
        |r| {
            Ok(Build {
                command: r.get(0)?,
                units: r.get(1)?,
                rebuilt: r.get(2)?,
                rebuilt_cpu_s: r.get(3)?,
                total_cpu_s: r.get(4)?,
            })
        },
    )?;
    let by_record: BTreeMap<i64, Build> = rows
        .into_iter()
        .filter(|b| wanted.contains(&b.command))
        .map(|b| (b.command, b))
        .collect();
    Ok(by_record.into_values().collect())
}
