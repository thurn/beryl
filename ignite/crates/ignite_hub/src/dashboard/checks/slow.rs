//! The Checks page's "What's slow?" section: the costliest checks, their median cost against the tip budget and their recent runs.
// Every section's `part` has the same signature, so the page can dispatch to them by name; a
// section reads only the window's fields, which clippy would rather it borrowed.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use rusqlite::Connection;

use ignite_core::time::Timestamp;

use super::charts::{number, spark};
use super::flaky::{ellipsized, family_chip, trimmed};
use super::{Window, card, headline, table};
use crate::dashboard::components::{self as c, esc};
use crate::dashboard::data::ReadError;

/// How many checks the section lists.
const TOP: usize = 10;

/// A tip budget's multiple past which the headline counts whole tip rounds.
const ROUNDS_FROM: f64 = 2.0;

/// The section's fragment, served at `/checks/part/<section>`, for the days in `window`.
pub fn part(conn: &Connection, window: Window, _now: Timestamp) -> Result<String, ReadError> {
    let mut select = conn.prepare_cached(
        "SELECT k.check_name, c.family, k.median, k.costs
         FROM check_costs k JOIN checks c ON c.name = k.check_name
         WHERE k.unit = 'instructions' AND k.median IS NOT NULL
         ORDER BY k.median DESC, k.check_name LIMIT ?1",
    )?;
    let rows: Vec<(String, String, f64, Vec<f64>)> = select
        .query_map([TOP as i64], |row| {
            let costs: String = row.get(3)?;
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                serde_json::from_str(&costs).unwrap_or_default(),
            ))
        })?
        .collect::<Result<_, _>>()?;
    let Some((_, top_family, top, _)) = rows.first() else {
        return Ok(c::empty("No check costs are recorded yet."));
    };
    let budget = window.tip_billions.filter(|b| b.is_finite() && *b > 0.0);
    let sentence = match budget {
        Some(budget) if *top > ROUNDS_FROM * budget => {
            let rounds = (top / budget).floor();
            format!("One {top_family} check costs more than {rounds:.0} whole tip rounds")
        }
        _ => format!(
            "The slowest check costs {} billion instructions",
            number(*top)
        ),
    };
    let mut list = String::new();
    let mut numbers = Vec::new();
    for (name, family, median, costs) in &rows {
        let multiple = budget.map(|budget| median / budget);
        let times = multiple.map_or(String::new(), |m| {
            format!("<span class=\"c-num\">{}×</span>", number(m))
        });
        list.push_str(&format!(
            "<div class=\"c-checks-flaky-row\">{}<span class=\"c-checks-flaky-name\" title=\"{}\">{}</span>\
             <span class=\"c-num\">{}</span>{times}{}</div>",
            family_chip(family, window.days),
            esc(name),
            esc(&ellipsized(&trimmed(name, family))),
            number(*median),
            spark(costs)
        ));
        let mut cells = vec![family.clone(), name.clone(), number(*median)];
        if let Some(multiple) = multiple {
            cells.push(number(multiple));
        }
        numbers.push(cells);
    }
    let mut head = vec!["Family", "Check", "Median (billions)"];
    if budget.is_some() {
        head.push("× tip budget");
    }
    Ok(headline(
        &sentence,
        "Median cost in billions of instructions over each check's recent runs.",
    ) + &card("Costliest checks", "", &(list + &table(&head, &numbers))))
}
