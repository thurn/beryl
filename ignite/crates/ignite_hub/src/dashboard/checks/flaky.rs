//! The Checks page's "What's flaky?" section: the checks that failed and then passed on the same inputs, by day.
// Every section's `part` has the same signature, so the page can dispatch to them by name; a
// section reads only the window's fields, which clippy would rather it borrowed.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, params};

use ignite_core::protocol::hub::CheckState;
use ignite_core::time::Timestamp;
use ignite_store::hub::check_state;

use super::charts::dot_strip;
use super::{Window, card, headline, table};
use crate::dashboard::components::{self as c, Tone, esc};
use crate::dashboard::data::ReadError;
use crate::dashboard::references::{percent_encode, ticket_url};

/// How many checks the section lists.
const TOP: usize = 10;

/// The longest check name shown whole, in characters.
const LONGEST_NAME: usize = 36;

/// A check's name without its family's prefix: `rust::unit::a` in family `rust` is
/// `unit::a`. A name that does not start with its family is kept whole.
pub(super) fn trimmed(name: &str, family: &str) -> String {
    let rest = name
        .strip_prefix(family)
        .map(|rest| rest.trim_start_matches(|ch: char| !ch.is_alphanumeric()))
        .filter(|rest| !rest.is_empty());
    rest.unwrap_or(name).to_owned()
}

/// `name` cut to [`LONGEST_NAME`] characters with an ellipsis in the middle.
pub(super) fn ellipsized(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= LONGEST_NAME {
        return name.to_owned();
    }
    let keep = LONGEST_NAME - 1;
    let head = keep.div_ceil(2);
    let tail = keep - head;
    let first: String = chars[..head].iter().collect();
    let last: String = chars[chars.len() - tail..].iter().collect();
    format!("{first}…{last}")
}

/// The family's chip, linking to its page.
pub(super) fn family_chip(family: &str, days: u32) -> String {
    format!(
        "<a href=\"checks/{}?days={days}\">{}</a>",
        esc(&percent_encode(family)),
        c::chip(family, Tone::Muted, None)
    )
}

/// The UTC days of the window, oldest first, as `YYYY-MM-DD`.
fn days_of(window: &Window) -> Vec<String> {
    let mut days: Vec<String> = (0..=window.days)
        .map(|i| window.since.plus_seconds(f64::from(i) * 86_400.0).day())
        .collect();
    days.dedup();
    days
}

/// One check's flaky reports in the window.
struct Flaky {
    name: String,
    family: String,
    total: u32,
    by_day: Vec<(String, u32)>,
}

/// The headline: a family that has more flaky checks than every other family together, or the
/// number of checks that gave flaky results.
fn headline_text(checks: &[Flaky], days: u32) -> String {
    let mut per_family: BTreeMap<&str, usize> = BTreeMap::new();
    for check in checks {
        *per_family.entry(check.family.as_str()).or_default() += 1;
    }
    let all = checks.len();
    if let Some((family, k)) = per_family.iter().max_by_key(|(_, k)| **k)
        && *k > all - *k
    {
        let checks = if *k == 1 { "check" } else { "checks" };
        return format!("{family} has {k} flaky {checks}, more than every other family together");
    }
    let (checks, gave) = if all == 1 {
        ("check", "gave")
    } else {
        ("checks", "gave")
    };
    format!("{all} {checks} {gave} flaky results in the last {days} days")
}

/// The section's fragment, served at `/checks/part/<section>`, for the days in `window`.
pub fn part(conn: &Connection, window: Window, _now: Timestamp) -> Result<String, ReadError> {
    let mut select = conn.prepare_cached(
        "SELECT f.check_name, c.family, substr(f.at, 1, 10), COUNT(*)
         FROM flaky f JOIN checks c ON c.name = f.check_name
         WHERE f.at >= ?1 GROUP BY f.check_name, substr(f.at, 1, 10)",
    )?;
    let rows = select.query_map(params![window.since.to_string()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, u32>(3)?,
        ))
    })?;
    let mut by_check: HashMap<String, Flaky> = HashMap::new();
    for row in rows {
        let (name, family, day, count) = row?;
        let entry = by_check.entry(name.clone()).or_insert_with(|| Flaky {
            name,
            family,
            total: 0,
            by_day: Vec::new(),
        });
        entry.total += count;
        entry.by_day.push((day, count));
    }
    if by_check.is_empty() {
        return Ok(c::empty(&format!(
            "No check gave flaky results in the last {} days.",
            window.days
        )));
    }
    let mut checks: Vec<Flaky> = by_check.into_values().collect();
    checks.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.name.cmp(&b.name)));
    let sentence = headline_text(&checks, window.days);
    let days = days_of(&window);
    let mut list = String::new();
    let mut numbers = Vec::new();
    for check in checks.iter().take(TOP) {
        let off = check_state::state(conn, &check.name)? == Some(CheckState::Off);
        let shown = ellipsized(&trimmed(&check.name, &check.family));
        let name = match check_state::flaky_ticket(conn, &check.name)? {
            Some(ticket) => format!(
                "<a href=\"{}\" title=\"{}\">{}</a>",
                esc(&ticket_url("/", &ticket)),
                esc(&check.name),
                esc(&shown)
            ),
            None => format!(
                "<span title=\"{}\">{}</span>",
                esc(&check.name),
                esc(&shown)
            ),
        };
        let chip = if off {
            c::chip("off", Tone::Muted, None)
        } else {
            String::new()
        };
        list.push_str(&format!(
            "<div class=\"c-checks-flaky-row\">{}<span class=\"c-checks-flaky-name\">{name} {chip}</span>\
             {}<span class=\"c-num\">{}</span></div>",
            family_chip(&check.family, window.days),
            dot_strip(&days, &check.by_day),
            check.total
        ));
        numbers.push(vec![
            check.family.clone(),
            check.name.clone(),
            check.total.to_string(),
            if off { "off" } else { "on" }.to_owned(),
        ]);
    }
    Ok(headline(
        &sentence,
        "Checks that failed, then passed on the same inputs, most reports first.",
    ) + &card(
        "Flaky reports by day",
        "",
        &(list + &table(&["Family", "Check", "Reports", "State"], &numbers)),
    ))
}
