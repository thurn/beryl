//! The Checks page's "Where does the time go?" section: how the CPU that `ignite test`, `ignite check`, `ignite land` and tip verification spent was split between compiling, running checks and the rest, by command, by compile unit and by family.
// Every section's `part` has the same signature, so the page can dispatch to them by name; a
// section reads only the window's fields, which clippy would rather it borrowed.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
// Sections are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use std::collections::BTreeMap;

use rusqlite::Connection;

use ignite_core::time::Timestamp;

use super::charts::{self, StackRow};
use super::{Window, card, headline, legend, table};
use crate::dashboard::components as c;
use crate::dashboard::data::ReadError;

/// The most rows a card lists.
const TOP: usize = 10;

/// What a record's CPU went to, by the record's `verb`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Activity {
    Compile,
    Run,
    Other,
}

impl Activity {
    /// `build` compiles; `test`, `check`, `land` and `tip` run checks; the rest is other.
    fn of(verb: &str) -> Activity {
        match verb {
            "build" => Activity::Compile,
            "test" | "check" | "land" | "tip" => Activity::Run,
            _ => Activity::Other,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Activity::Compile => "Compiling",
            Activity::Run => "Running checks",
            Activity::Other => "Other",
        }
    }

    fn colour(self) -> &'static str {
        match self {
            Activity::Compile => "--act-compile",
            Activity::Run => "--act-run",
            Activity::Other => "--act-other",
        }
    }
}

/// The commands a record's `class` names, in the order the chart lists them: the label, the
/// line under it and the classes that count as it.
const COMMANDS: [(&str, &str, &[&str]); 4] = [
    (
        "Your own commands",
        "ignite test · check · build",
        &["agent"],
    ),
    ("Landing", "ignite land", &["land"]),
    ("Tip verification", "", &["tip"]),
    ("Idle and batch", "", &["idle", "batch"]),
];

/// The commands that run checks, as the family card splits them, each with its colour.
const KINDS: [(&str, &str); 3] = [
    ("Your own commands", "--where-agent"),
    ("Landing", "--where-land"),
    ("Tip verification", "--where-tip"),
];

/// Core-hours from core-seconds.
fn hours(cpu_s: f64) -> f64 {
    cpu_s / 3600.0
}

/// The section's fragment, served at `/checks/part/<section>`, for the days in `window`.
pub fn part(conn: &Connection, window: Window, _now: Timestamp) -> Result<String, ReadError> {
    let since = window.since.to_string();
    // CPU by verb and class, from the indexed time range.
    let mut stmt = conn.prepare(
        "SELECT verb, class, SUM(cpu_s) FROM records WHERE at >= ?1 AND cpu_s > 0
         GROUP BY verb, class",
    )?;
    let mut totals: BTreeMap<Activity, f64> = BTreeMap::new();
    let mut by_command: Vec<[f64; 3]> = vec![[0.0; 3]; COMMANDS.len()];
    for row in stmt.query_map([&since], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, f64>(2)?,
        ))
    })? {
        let (verb, class, cpu_s) = row?;
        let activity = Activity::of(&verb);
        *totals.entry(activity).or_default() += cpu_s;
        // A class that names no command is counted with idle and batch work.
        let command = COMMANDS
            .iter()
            .position(|(_, _, classes)| classes.contains(&class.as_str()))
            .unwrap_or(COMMANDS.len() - 1);
        by_command[command][activity as usize] += cpu_s;
    }
    let total: f64 = totals.values().sum();
    if total <= 0.0 {
        return Ok(c::empty("No CPU time is recorded for this window yet."));
    }
    let compile = totals.get(&Activity::Compile).copied().unwrap_or(0.0);
    let run = totals.get(&Activity::Run).copied().unwrap_or(0.0);
    let other = totals.get(&Activity::Other).copied().unwrap_or(0.0);

    let sentence = if compile > run {
        "Compiling uses more CPU than running every check combined".to_owned()
    } else {
        format!(
            "Running checks uses {:.0}% of CPU; compiling uses {:.0}%",
            run / total * 100.0,
            compile / total * 100.0
        )
    };
    let lede = format!(
        "{} core-hours in the last {} {}: {} compiling, {} running checks, {} other.",
        charts::number(hours(total)),
        window.days,
        if window.days == 1 { "day" } else { "days" },
        charts::number(hours(compile)),
        charts::number(hours(run)),
        charts::number(hours(other)),
    );

    let overview = overview_card(&totals, &by_command);
    Ok(headline(&sentence, &lede)
        + &overview
        + "<div class=\"c-checks-cards\">"
        + &compile_card(conn, &since)?
        + &family_card(conn, &since)?
        + "</div>")
}

/// The card of compile time by crate: `compile_units` of builds and test builds in the window,
/// the ten crates that cost the most, a crate's test target as `<crate> (test)`.
fn compile_card(conn: &Connection, since: &str) -> Result<String, ReadError> {
    let mut stmt = conn.prepare(
        "SELECT cu.crate_name, cu.mode, SUM(cu.cpu_s), SUM(cu.rebuilt), COUNT(*)
         FROM compile_units cu JOIN records r ON r.id = cu.record
         WHERE r.at >= ?1 AND cu.mode IN ('build', 'test')
         GROUP BY cu.crate_name, cu.mode",
    )?;
    let mut units: Vec<(String, f64, i64, i64)> = stmt
        .query_map([since], |row| {
            let name: String = row.get(0)?;
            let mode: String = row.get(1)?;
            let label = if mode == "test" {
                format!("{name} (test)")
            } else {
                name
            };
            Ok((label, row.get(2)?, row.get(3)?, row.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    units.retain(|unit| unit.1 > 0.0);
    units.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    units.truncate(TOP);
    if units.is_empty() {
        return Ok(card(
            "Compiling by crate",
            "",
            &c::empty("No compile times are recorded for this window yet."),
        ));
    }
    let bars: Vec<(String, f64, String)> = units
        .iter()
        .map(|(label, cpu_s, rebuilt, count)| {
            (
                label.clone(),
                hours(*cpu_s),
                format!(
                    "{label}: {} core-h, rebuilt {rebuilt} of {count} builds",
                    charts::number(hours(*cpu_s))
                ),
            )
        })
        .collect();
    let rows: Vec<Vec<String>> = units
        .iter()
        .map(|(label, cpu_s, rebuilt, count)| {
            vec![
                label.clone(),
                charts::number(hours(*cpu_s)),
                rebuilt.to_string(),
                count.to_string(),
            ]
        })
        .collect();
    Ok(card(
        "Compiling by crate",
        "Core-hours, the ten crates that cost the most.",
        &(charts::bar_list(&bars, "--act-compile", "core-h")
            + &table(&["Crate", "Core-hours", "Rebuilt", "Builds"], &rows)),
    ))
}

/// The card of check time by family: records of run verbs, the ten families that cost the most,
/// each bar split by the command that ran them.
fn family_card(conn: &Connection, since: &str) -> Result<String, ReadError> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(family, 'No family'), class, SUM(cpu_s) FROM records
         WHERE at >= ?1 AND cpu_s > 0 AND verb IN ('test', 'check', 'land', 'tip')
         GROUP BY 1, class",
    )?;
    let mut families: BTreeMap<String, [f64; 3]> = BTreeMap::new();
    for row in stmt.query_map([since], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, f64>(2)?,
        ))
    })? {
        let (family, class, cpu_s) = row?;
        let slot = match class.as_str() {
            "agent" => 0,
            "land" => 1,
            "tip" => 2,
            _ => continue,
        };
        families.entry(family).or_default()[slot] += cpu_s;
    }
    let mut ranked: Vec<(String, [f64; 3])> = families.into_iter().collect();
    ranked.sort_by(|a, b| {
        b.1.iter()
            .sum::<f64>()
            .total_cmp(&a.1.iter().sum::<f64>())
            .then_with(|| a.0.cmp(&b.0))
    });
    ranked.truncate(TOP);
    if ranked.is_empty() {
        return Ok(card(
            "Running checks by family",
            "",
            &c::empty("No check times are recorded for this window yet."),
        ));
    }
    let stack: Vec<StackRow> = ranked
        .iter()
        .map(|(family, values)| StackRow {
            label: family.clone(),
            sublabel: String::new(),
            segments: KINDS
                .iter()
                .zip(values)
                .map(|((kind, colour), v)| {
                    (
                        hours(*v),
                        *colour,
                        format!("{family} · {kind}\n{} core-h", charts::number(hours(*v))),
                    )
                })
                .collect(),
        })
        .collect();
    let rows: Vec<Vec<String>> = ranked
        .iter()
        .map(|(family, values)| {
            let mut row = vec![family.clone()];
            row.extend(values.iter().map(|v| charts::number(hours(*v))));
            row.push(charts::number(hours(values.iter().sum())));
            row
        })
        .collect();
    Ok(card(
        "Running checks by family",
        "Core-hours, the ten families that cost the most.",
        &(legend(&KINDS.map(|(kind, colour)| (kind, colour)))
            + &charts::stacked_rows(&stack, 0.0, "core-h")
            + &table(
                &[
                    "Family",
                    "Your own commands",
                    "Landing",
                    "Tip verification",
                    "Total",
                ],
                &rows,
            )),
    ))
}

/// The card of the whole split by activity, with the bars of each command under it.
fn overview_card(totals: &BTreeMap<Activity, f64>, by_command: &[[f64; 3]]) -> String {
    let parts: Vec<(String, f64, &str)> = [Activity::Compile, Activity::Run, Activity::Other]
        .iter()
        .map(|a| {
            (
                a.label().to_owned(),
                hours(totals.get(a).copied().unwrap_or(0.0)),
                a.colour(),
            )
        })
        .filter(|(_, value, _)| *value > 0.0)
        .collect();
    let whole = charts::segmented(&parts, true);

    let activities = [Activity::Compile, Activity::Run, Activity::Other];
    let stack: Vec<StackRow> = COMMANDS
        .iter()
        .zip(by_command)
        .filter(|(_, values)| values.iter().sum::<f64>() > 0.0)
        .map(|((label, sublabel, _), values)| StackRow {
            label: (*label).to_owned(),
            sublabel: (*sublabel).to_owned(),
            segments: activities
                .iter()
                .map(|a| {
                    (
                        hours(values[*a as usize]),
                        a.colour(),
                        format!(
                            "{label} · {}\n{} core-h",
                            a.label(),
                            charts::number(hours(values[*a as usize]))
                        ),
                    )
                })
                .collect(),
        })
        .collect();
    let command_rows: Vec<Vec<String>> = COMMANDS
        .iter()
        .zip(by_command)
        .filter(|(_, values)| values.iter().sum::<f64>() > 0.0)
        .map(|((label, _, _), values)| {
            let mut row = vec![(*label).to_owned()];
            row.extend(values.iter().map(|v| charts::number(hours(*v))));
            row.push(charts::number(hours(values.iter().sum())));
            row
        })
        .collect();

    card(
        "CPU by activity and command",
        "Core-hours; each command's bar is split the way the whole is.",
        &(whole
            + &legend(&[
                ("Compiling", "--act-compile"),
                ("Running checks", "--act-run"),
                ("Other", "--act-other"),
            ])
            + &charts::stacked_rows(&stack, 0.0, "core-h")
            + &table(
                &["Command", "Compiling", "Running checks", "Other", "Total"],
                &command_rows,
            )),
    )
}
