//! The Checks page's "Which checks run where, and are they worth it?" section: one row per check family: how many checks it has, the strictest place each runs, its CPU, its flaky checks and the bugs it caught.
// Every section's `part` has the same signature, so the page can dispatch to them by name; a
// section reads only the window's fields, which clippy would rather it borrowed.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use std::cmp::Ordering;
use std::collections::HashMap;

use rusqlite::{Connection, params};

use ignite_core::protocol::hub::RunStage;
use ignite_core::time::Timestamp;
use ignite_store::hub::check_run_days::{self, FamilyStages};

use super::catches::{self, Catch, Key};
use super::charts::{number, segmented};
use super::{Window, headline, legend, table};
use crate::dashboard::components::{self as c, Tone, esc};
use crate::dashboard::data::ReadError;
use crate::dashboard::references::percent_encode;

/// The `records` verbs that run checks, whose CPU a family's cost counts.
const RUN_VERBS: &str = "('test', 'check', 'land')";

/// A family spending more core-hours a week than this and catching no bug is red.
pub const COSTLY_CORE_H_WEEK: f64 = 5.0;

/// Core-hours per bug under this is green: the family pays for itself.
const CHEAP_PER_BUG: f64 = 2.0;

/// Core-hours per bug over this is red.
const DEAR_PER_BUG: f64 = 20.0;

/// The longest window the page offers, in days, which "no runs" looks back over.
const LONGEST_DAYS: f64 = 30.0;

/// One family's row of the table, over a window.
#[derive(Clone, Debug)]
pub struct FamilyRow {
    pub family: String,
    /// Where its checks ran in the window, and how many ran nowhere.
    pub stages: FamilyStages,
    /// Checks that are not switched off.
    pub checks: u64,
    /// Core-hours its check runs used in the whole window.
    pub core_h: f64,
    /// The same, per week.
    pub core_h_week: f64,
    /// Flaky reports in the window.
    pub flaky: u64,
    /// Regression and flaky tickets closed in the window by a change to product code.
    pub bugs: u64,
    /// Those closed with no change to product code.
    pub none: u64,
    /// It has checks, and none of them ran in the last 30 days.
    pub idle_30_days: bool,
}

impl FamilyRow {
    /// Core-hours spent per bug caught; `None` when it caught none.
    pub fn core_h_per_bug(&self) -> Option<f64> {
        (self.bugs > 0).then(|| self.core_h / self.bugs as f64)
    }

    /// It caught nothing and costs more than [`COSTLY_CORE_H_WEEK`] a week.
    pub fn costly_and_idle(&self) -> bool {
        self.bugs == 0 && self.core_h_week > COSTLY_CORE_H_WEEK
    }
}

/// A count per family from `sql`, which selects a family and a number and takes the window's
/// start as `?1`.
fn per_family<T: rusqlite::types::FromSql>(
    conn: &Connection,
    sql: &str,
    since: &str,
) -> Result<HashMap<String, T>, ReadError> {
    let mut select = conn.prepare_cached(sql)?;
    let rows = select.query_map(params![since], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// One row for every family in `checks`, over `window`: the one query behind both this table
/// and the per-check rows of a family's page. Each row's numbers come from an indexed time
/// range: `records_at`, `check_fix_outcomes_by_time`, and the days in `check_run_days`.
pub fn family_rows(
    conn: &Connection,
    window: &Window,
    now: Timestamp,
) -> Result<Vec<FamilyRow>, ReadError> {
    let since = window.since.to_string();
    let cpu: HashMap<String, f64> = per_family(
        conn,
        &format!(
            "SELECT family, SUM(cpu_s) FROM records
             WHERE at >= ?1 AND verb IN {RUN_VERBS} AND family IS NOT NULL GROUP BY family"
        ),
        &since,
    )?;
    let flaky: HashMap<String, i64> = per_family(
        conn,
        "SELECT c.family, COUNT(*) FROM flaky f JOIN checks c ON c.name = f.check_name
         WHERE f.at >= ?1 GROUP BY c.family",
        &since,
    )?;
    let outcome = |name: &str| {
        per_family::<i64>(
            conn,
            &format!(
                "SELECT c.family, COUNT(*) FROM check_fix_outcomes o
                 JOIN checks c ON c.name = o.check_name
                 WHERE o.at >= ?1 AND o.outcome = '{name}' GROUP BY c.family"
            ),
            &since,
        )
    };
    let bugs = outcome("product")?;
    let none = outcome("none")?;
    let stages = check_run_days::by_family(conn, &window.since_day)?;
    let month = if window.days >= 30 {
        None
    } else {
        let since_day = now.plus_seconds(-LONGEST_DAYS * 86_400.0).day();
        Some(check_run_days::by_family(conn, &since_day)?)
    };
    let weeks = f64::from(window.days) / 7.0;
    let count = |map: &HashMap<String, i64>, family: &str| {
        map.get(family)
            .map_or(0, |n| u64::try_from(*n).unwrap_or_default())
    };
    Ok(stages
        .into_iter()
        .map(|stages| {
            let family = stages.family.clone();
            let ran = |s: &FamilyStages| s.stages.iter().sum::<u64>() + s.unknown;
            let checks = ran(&stages) + stages.not_run;
            let in_month = match &month {
                None => &stages,
                Some(month) => month.iter().find(|m| m.family == family).unwrap_or(&stages),
            };
            let core_h = cpu.get(&family).copied().unwrap_or_default() / 3600.0;
            FamilyRow {
                checks,
                core_h,
                core_h_week: core_h / weeks,
                flaky: count(&flaky, &family),
                bugs: count(&bugs, &family),
                none: count(&none, &family),
                idle_30_days: checks > 0 && ran(in_month) == 0,
                family,
                stages,
            }
        })
        .collect())
}

/// The table's columns: the `?sort=` value, the heading and whether the largest comes first.
const COLUMNS: [(&str, &str, bool); 7] = [
    ("family", "Family", false),
    ("checks", "Checks", true),
    ("where", "Where it runs", true),
    ("cost", "Core-h / week", true),
    ("flaky", "Flaky", true),
    ("bugs", "Bugs caught", true),
    ("none", "No fix needed", true),
];

/// The sort key of the last column, which has no place in [`COLUMNS`] only because it sorts
/// ascending: the cheapest bug first.
const PER_BUG: &str = "perbug";

/// The column the table sorts by when the address names none.
const DEFAULT_SORT: &str = "cost";

/// Orders `rows` by the column `sort` names; an unknown name sorts by cost. Ties go by family.
fn sorted(mut rows: Vec<FamilyRow>, sort: &str) -> Vec<FamilyRow> {
    let by = |a: &FamilyRow, b: &FamilyRow| -> Ordering {
        let float = |x: f64, y: f64| y.partial_cmp(&x).unwrap_or(Ordering::Equal);
        match sort {
            "family" => a.family.cmp(&b.family),
            "checks" => b.checks.cmp(&a.checks),
            "where" => {
                let gate = |r: &FamilyRow| r.stages.count(RunStage::Gate);
                gate(b).cmp(&gate(a))
            }
            "flaky" => b.flaky.cmp(&a.flaky),
            "bugs" => b.bugs.cmp(&a.bugs),
            "none" => b.none.cmp(&a.none),
            PER_BUG => {
                let key = |r: &FamilyRow| r.core_h_per_bug().unwrap_or(f64::INFINITY);
                float(key(b), key(a))
            }
            _ => float(a.core_h_week, b.core_h_week),
        }
    };
    rows.sort_by(|a, b| by(a, b).then_with(|| a.family.cmp(&b.family)));
    rows
}

/// "family" or "families" for `n`.
fn families(n: usize) -> String {
    format!("{n} {}", if n == 1 { "family" } else { "families" })
}

/// The headline: the fewest families that hold 90% of the bugs, and how many spend much and
/// find none. `None` when no family caught a bug.
fn headline_text(rows: &[FamilyRow]) -> Option<String> {
    let total: u64 = rows.iter().map(|r| r.bugs).sum();
    if total == 0 {
        return None;
    }
    let mut bugs: Vec<u64> = rows.iter().map(|r| r.bugs).collect();
    bugs.sort_unstable_by(|a, b| b.cmp(a));
    let (mut held, mut n) = (0, 0);
    for found in bugs {
        if held * 10 >= total * 9 {
            break;
        }
        held += found;
        n += 1;
    }
    let percent = (100.0 * held as f64 / total as f64).round();
    let idle: Vec<&FamilyRow> = rows.iter().filter(|r| r.costly_and_idle()).collect();
    let hours: f64 = idle.iter().map(|r| r.core_h_week).sum();
    let find = if n == 1 { "finds" } else { "find" };
    let spend = if idle.len() == 1 { "spends" } else { "spend" };
    Some(if idle.is_empty() {
        format!("{} {find} {percent}% of bugs", families(n))
    } else {
        format!(
            "{} {find} {percent}% of bugs; {} {spend} {} core-hours a week finding none",
            families(n),
            families(idle.len()),
            number(hours)
        )
    })
}

/// The thin bar of where a family's checks run.
fn where_bar(stages: &FamilyStages) -> String {
    let count = |stage| stages.count(stage) as f64;
    let after = "color-mix(in srgb, var(--where-tip) 40%, transparent)";
    // Switched-off checks are drawn in a faint grey: `segmented` has no outline.
    let faint = "color-mix(in srgb, var(--tone-muted) 25%, transparent)";
    let other = count(RunStage::Agent) + count(RunStage::Other) + stages.unknown as f64;
    segmented(
        &[
            (
                "Landing gate".to_owned(),
                count(RunStage::Gate),
                "--where-land",
            ),
            (
                "Before promotion".to_owned(),
                count(RunStage::TipBefore),
                "--where-tip",
            ),
            (
                "After promotion".to_owned(),
                count(RunStage::TipAfter),
                after,
            ),
            ("Agents and others".to_owned(), other, "--act-other"),
            ("Not run".to_owned(), stages.not_run as f64, "--tone-muted"),
            ("Off".to_owned(), stages.off as f64, faint),
        ],
        false,
    )
}

/// The cell of core-hours per bug: green when cheap, red when dear or when nothing was caught
/// at a high cost.
fn per_bug_cell(row: &FamilyRow) -> String {
    let tone =
        |tone: Tone, text: &str| format!("<span class=\"c-tone-{}\">{text}</span>", tone.name());
    match row.core_h_per_bug() {
        Some(per_bug) if per_bug < CHEAP_PER_BUG => tone(Tone::Green, &number(per_bug)),
        Some(per_bug) if per_bug > DEAR_PER_BUG => tone(Tone::Red, &number(per_bug)),
        Some(per_bug) => number(per_bug),
        None if row.costly_and_idle() => tone(Tone::Red, "none caught"),
        None => "–".to_owned(),
    }
}

/// A count as a cell: "–" for none.
fn count_cell(n: u64) -> String {
    if n == 0 {
        "–".to_owned()
    } else {
        n.to_string()
    }
}

/// One table row: `name` (already HTML) in the first cell, then the columns of [`COLUMNS`] and
/// the core-hours per bug. `bugs` is the HTML of the "Bugs caught" cell (see [`catches::cell`]). `max` is the largest core-hours per week in the table, which the
/// inline bar is drawn against. Used for a family's row here and a check's row on its page.
pub fn row_html(name: &str, row: &FamilyRow, max: f64, bugs: &str) -> String {
    let width = if max > 0.0 {
        100.0 * row.core_h_week / max
    } else {
        0.0
    };
    format!(
        "<tr><td>{name}</td>\
         <td class=\"c-num\">{}</td><td class=\"c-checks-where\">{}</td>\
         <td class=\"c-num\"><span class=\"c-checks-inline-bar\"><i style=\"width:{width:.1}%\"></i></span>{}</td>\
         <td class=\"c-num\">{}</td><td class=\"c-num\">{}</td><td class=\"c-num\">{}</td>\
         <td class=\"c-num\">{}</td></tr>",
        row.checks,
        where_bar(&row.stages),
        number(row.core_h_week),
        count_cell(row.flaky),
        bugs,
        count_cell(row.none),
        per_bug_cell(row),
    )
}

/// The table: a header of sort links, then one row per family.
fn render(
    rows: &[FamilyRow],
    sort: &str,
    window: &Window,
    catches: &HashMap<String, Vec<Catch>>,
) -> String {
    let max = rows.iter().map(|r| r.core_h_week).fold(0.0, f64::max);
    let head: String = COLUMNS
        .iter()
        .map(|(key, label, _)| (*key, *label))
        .chain([(PER_BUG, "Core-h per bug")])
        .map(|(key, label)| {
            let numeric = !matches!(key, "family" | "where");
            let current = if key == sort {
                " aria-sort=\"descending\""
            } else {
                ""
            };
            let class = if numeric { " class=\"c-num\"" } else { "" };
            format!(
                "<th{class}{current}><a href=\"?days={}&amp;sort={key}#inventory\">{label}</a></th>",
                window.days
            )
        })
        .collect();
    let body: String = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let chip = if row.idle_30_days {
                c::chip("no runs in 30 days", Tone::Muted, None)
            } else {
                String::new()
            };
            let name = format!(
                "<a href=\"checks/{}?days={}\">{}</a> {chip}",
                percent_encode(&row.family),
                window.days,
                esc(&row.family),
            );
            let bugs = catches::cell(
                row.bugs,
                &row.family,
                &format!("catches-{i}"),
                catches.get(&row.family),
                window.github.as_deref(),
            );
            row_html(&name, row, max, &bugs)
        })
        .collect();
    format!(
        "<div class=\"c-table\"><table class=\"c-checks-table c-checks-sortable\"><thead><tr>{head}</tr></thead>\
         <tbody>{body}</tbody></table></div>"
    )
}

/// The section's fragment, served at `/checks/part/<section>`, for the days in `window`.
pub fn part(conn: &Connection, window: Window, now: Timestamp) -> Result<String, ReadError> {
    let rows = family_rows(conn, &window, now)?;
    if rows.is_empty() {
        return Ok(c::empty("No checks are recorded yet."));
    }
    let sort = window
        .sort
        .as_deref()
        .filter(|s| *s == PER_BUG || COLUMNS.iter().any(|(key, _, _)| key == s))
        .unwrap_or(DEFAULT_SORT)
        .to_owned();
    let sentence =
        headline_text(&rows).unwrap_or_else(|| "No bugs were caught in this window".to_owned());
    let lede =
        "Bugs caught are fixes that changed product code. Fixes that needed none are shown apart.";
    let keys = legend(&[
        ("Landing gate", "--where-land"),
        ("Before promotion", "--where-tip"),
        (
            "After promotion",
            "color-mix(in srgb, var(--where-tip) 40%, transparent)",
        ),
        ("Not run", "--tone-muted"),
    ]);
    let catches = catches::by(conn, Key::Family, None, &window.since.to_string())?;
    let numbers: Vec<Vec<String>> = sorted(rows.clone(), &sort)
        .iter()
        .map(|r| {
            vec![
                r.family.clone(),
                r.checks.to_string(),
                number(r.core_h_week),
                r.flaky.to_string(),
                r.bugs.to_string(),
                r.none.to_string(),
                r.core_h_per_bug().map_or("–".to_owned(), number),
            ]
        })
        .collect();
    Ok(headline(&sentence, lede)
        + &keys
        + &render(&sorted(rows, &sort), &sort, &window, &catches)
        + &table(
            &[
                "Family",
                "Checks",
                "Core-h / week",
                "Flaky",
                "Bugs caught",
                "No fix needed",
                "Core-h per bug",
            ],
            &numbers,
        ))
}
