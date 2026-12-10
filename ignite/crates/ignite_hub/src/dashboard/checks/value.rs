//! The Checks page's "Which checks catch bugs for what they cost?" section: each family's CPU against the bugs it caught, on log scales.
// Every section's `part` has the same signature, so the page can dispatch to them by name; a
// section reads only the window's fields, which clippy would rather it borrowed.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]

use rusqlite::Connection;

use ignite_core::time::Timestamp;

use super::charts::{Point, number, scatter_log};
use super::inventory::family_rows;
use super::{Window, card, headline, table};
use crate::dashboard::components as c;
use crate::dashboard::data::ReadError;

/// The section's fragment, served at `/checks/part/<section>`, for the days in `window`.
pub fn part(conn: &Connection, window: Window, now: Timestamp) -> Result<String, ReadError> {
    let rows = family_rows(conn, &window, now)?;
    if rows.iter().all(|r| r.core_h_week <= 0.0) {
        return Ok(c::empty("No check CPU is recorded in this window."));
    }
    let points: Vec<Point> = rows
        .iter()
        .map(|r| Point {
            label: r.family.clone(),
            x: r.core_h_week,
            y: r.bugs as f64,
            count: r.checks as f64,
            title: format!(
                "{}: {} core-h / week, {} bugs caught, {} checks",
                r.family,
                number(r.core_h_week),
                r.bugs,
                r.checks
            ),
        })
        .collect();
    let chart = scatter_log(
        &points,
        "core-hours per week (log scale) →",
        "bugs caught (log scale) ↑",
    );
    let numbers: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            vec![
                r.family.clone(),
                r.checks.to_string(),
                number(r.core_h_week),
                r.bugs.to_string(),
            ]
        })
        .collect();
    Ok(headline(
        "Cost against bugs caught, per family",
        "Up and to the left is cheap and useful. Down and to the right is where to cut.",
    ) + &card(
        "Families",
        "Each dot's area grows with its number of checks.",
        &chart,
    ) + &table(
        &["Family", "Checks", "Core-h / week", "Bugs caught"],
        &numbers,
    ))
}
