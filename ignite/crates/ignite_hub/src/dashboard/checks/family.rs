//! The page of one check family, at `/checks/<family>`: its checks, where each runs, and what
//! they cost and caught over the window.
// The page takes the window by value like every section's `part`, and reads only its fields.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]

use std::cmp::Ordering;
use std::collections::HashMap;

use rusqlite::{Connection, params};

use ignite_core::protocol::hub::RunStage;
use ignite_core::time::Timestamp;
use ignite_store::hub::check_run_days::{self, CheckStages, FamilyStages};

use super::catches::{self, Key};
use super::inventory::{FamilyRow, row_html};
use super::{Window, headline};
use crate::dashboard::components::{self as c, esc};
use crate::dashboard::data::ReadError;

/// The most checks the page lists; the rest are only counted.
pub const LISTED: usize = 200;

/// The headings of the table: the inventory's columns, with a check in place of a family.
const HEADINGS: [&str; 8] = [
    "Check",
    "Checks",
    "Where it runs",
    "Core-h / week",
    "Flaky",
    "Bugs caught",
    "No fix needed",
    "Core-h per bug",
];

/// A count per check from `sql`, which selects a check name and a number for the family `?1`
/// from the window's start `?2`.
fn per_check(
    conn: &Connection,
    sql: &str,
    family: &str,
    since: &str,
) -> Result<HashMap<String, u64>, ReadError> {
    let mut select = conn.prepare_cached(sql)?;
    let rows = select.query_map(params![family, since], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut counts = HashMap::new();
    for row in rows {
        let (name, n) = row?;
        counts.insert(name, u64::try_from(n).unwrap_or_default());
    }
    Ok(counts)
}

/// A check as one row of the table: it is the only check of its "family", counted in the
/// strictest stage it ran in, so the inventory's row function draws it unchanged.
fn row_of(check: &CheckStages, window: &Window) -> FamilyRow {
    let mut stages = FamilyStages {
        family: check.check.clone(),
        ..FamilyStages::default()
    };
    match check.stages.first() {
        Some(first) => match first.stage {
            Some(stage) => {
                let index = RunStage::ALL.iter().position(|s| *s == stage);
                stages.stages[index.unwrap_or_default()] = 1;
            }
            None => stages.unknown = 1,
        },
        None if check.off => stages.off = 1,
        None => stages.not_run = 1,
    }
    let core_h = check.stages.iter().map(|s| s.cpu_s).sum::<f64>() / 3600.0;
    FamilyRow {
        family: check.check.clone(),
        stages,
        checks: u64::from(!check.off),
        core_h,
        core_h_week: core_h / (f64::from(window.days) / 7.0),
        flaky: 0,
        bugs: 0,
        none: 0,
        idle_30_days: false,
    }
}

/// The body of the page of `family`, for the days in `window`.
pub fn part(
    conn: &Connection,
    family: &str,
    window: Window,
    _now: Timestamp,
) -> Result<String, ReadError> {
    let checks = check_run_days::by_check(conn, family, &window.since_day)?;
    if checks.is_empty() {
        return Ok(c::empty("No checks are recorded for this family."));
    }
    let since = window.since.to_string();
    let flaky = per_check(
        conn,
        "SELECT f.check_name, COUNT(*) FROM flaky f JOIN checks c ON c.name = f.check_name
         WHERE c.family = ?1 AND f.at >= ?2 GROUP BY f.check_name",
        family,
        &since,
    )?;
    let outcome = |name: &str| {
        per_check(
            conn,
            &format!(
                "SELECT o.check_name, COUNT(*) FROM check_fix_outcomes o
                 JOIN checks c ON c.name = o.check_name
                 WHERE c.family = ?1 AND o.at >= ?2 AND o.outcome = '{name}'
                 GROUP BY o.check_name"
            ),
            family,
            &since,
        )
    };
    let bugs = outcome("product")?;
    let none = outcome("none")?;
    let catches = catches::by(conn, Key::Check, Some(family), &since)?;
    // The median cost of one run, which orders checks that used no recorded CPU time.
    let mut select = conn.prepare_cached(
        "SELECT k.check_name, k.median FROM check_costs k JOIN checks c ON c.name = k.check_name
         WHERE c.family = ?1 AND k.median IS NOT NULL",
    )?;
    let medians: HashMap<String, f64> = select
        .query_map(params![family], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;

    let total = checks.len();
    let mut rows: Vec<FamilyRow> = checks
        .iter()
        .map(|check| {
            let mut row = row_of(check, &window);
            row.flaky = flaky.get(&check.check).copied().unwrap_or_default();
            row.bugs = bugs.get(&check.check).copied().unwrap_or_default();
            row.none = none.get(&check.check).copied().unwrap_or_default();
            row
        })
        .collect();
    let median = |row: &FamilyRow| medians.get(&row.family).copied().unwrap_or_default();
    let by = |x: f64, y: f64| y.partial_cmp(&x).unwrap_or(Ordering::Equal);
    rows.sort_by(|a, b| {
        by(a.core_h, b.core_h)
            .then_with(|| by(median(a), median(b)))
            .then_with(|| a.family.cmp(&b.family))
    });
    rows.truncate(LISTED);

    let max = rows.iter().map(|r| r.core_h_week).fold(0.0, f64::max);
    let head: String = HEADINGS
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let class = if matches!(i, 0 | 2) {
                ""
            } else {
                " class=\"c-num\""
            };
            format!("<th{class}>{label}</th>")
        })
        .collect();
    // A check's name is plain text: the hub serves no page of what `ignite why` prints.
    let body: String = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let bugs = catches::cell(
                row.bugs,
                &row.family,
                &format!("catches-{i}"),
                catches.get(&row.family),
                window.github.as_deref(),
            );
            row_html(&esc(&row.family), row, max, &bugs)
        })
        .collect();
    let rest = if total > LISTED {
        format!("<p class=\"c-checks-lede\">and {} more</p>", total - LISTED)
    } else {
        String::new()
    };
    let sentence = format!(
        "{total} {} in this family",
        if total == 1 { "check" } else { "checks" }
    );
    Ok(headline(&sentence, "The most costly checks come first.")
        + &format!(
            "<div class=\"c-table\"><table class=\"c-checks-table\"><thead><tr>{head}</tr></thead>\
             <tbody>{body}</tbody></table></div>{rest}"
        ))
}
