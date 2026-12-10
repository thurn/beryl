//! The Checks page's "Is anything blocking master?" section: whether anything holds `master`'s promotion now: how long it has been held, the tip being verified and the checks that hold it, with tip rounds by day and the week's headline figures.
// Every section's `part` has the same signature, so the page can dispatch to them by name; a
// section reads only the window's fields, which clippy would rather it borrowed.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
// Sections are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use rusqlite::Connection;

use ignite_core::time::Timestamp;

use super::charts::{self, Segment};
use super::{Window, card, headline, legend, short_date, table};
use crate::dashboard::attention::age;
use crate::dashboard::components::{self as c, Tone, esc};
use crate::dashboard::data::ReadError;
use crate::dashboard::references::{dashboard_root, display_id, ticket_url};
use crate::dashboard::tips::{short, tip_tone};

/// A tip as the hub recorded it: its commit, when it was first seen and its state.
struct Tip {
    commit: String,
    seen: String,
    state: String,
}

/// The tips with their states, newest first, seen from `since_day` on, and the newest
/// verified tip whatever its age.
fn read_tips(conn: &Connection) -> Result<(Vec<Tip>, Option<Tip>), ReadError> {
    let pick = |row: &rusqlite::Row<'_>| {
        Ok(Tip {
            commit: row.get(0)?,
            seen: row.get(1)?,
            state: row.get(2)?,
        })
    };
    let verified = conn
        .query_row(
            "SELECT commit_sha, seen, state FROM tips WHERE state = 'verified'
             ORDER BY seen DESC LIMIT 1",
            [],
            pick,
        )
        .ok();
    let newer = match &verified {
        Some(tip) => {
            let mut statement = conn.prepare(
                "SELECT commit_sha, seen, state FROM tips WHERE seen > ?1
                 ORDER BY seen DESC, commit_sha",
            )?;
            statement
                .query_map([&tip.seen], pick)?
                .collect::<Result<Vec<_>, _>>()?
        }
        None => Vec::new(),
    };
    Ok((newer, verified))
}

/// How long until `expires`, in the units `age` uses for the past.
fn left(now: Timestamp, expires: &str) -> String {
    let Ok(expires) = Timestamp::parse(expires) else {
        return "unknown".to_owned();
    };
    let seconds = expires.seconds_since(now).max(0.0);
    if seconds < 90.0 {
        format!("{} s", seconds.round())
    } else {
        format!("{} min", (seconds / 60.0).round())
    }
}

/// The "Held by" rows: open regressions first seen at one of the `blockers` commits, then the
/// families that machines hold claims on at the newest tip.
fn held_by(
    conn: &Connection,
    blockers: &[&Tip],
    newest: &str,
    now: Timestamp,
) -> Result<String, ReadError> {
    let root = dashboard_root();
    let mut rows = Vec::new();
    let mut statement = conn.prepare(
        "SELECT r.check_name, r.ticket, r.first_bad, k.family
         FROM regressions r LEFT JOIN checks k ON k.name = r.check_name
         WHERE r.state IN ('open', 'reopened') ORDER BY r.check_name",
    )?;
    let regressions = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (check, ticket, first_bad, family) in regressions {
        if !blockers.iter().any(|tip| tip.commit == first_bad) {
            continue;
        }
        let chip = family.map_or_else(String::new, |family| {
            " ".to_owned() + &c::chip(&family, Tone::Muted, None)
        });
        rows.push(c::row(
            &(c::dot(Tone::Red, "✕", None)
                + " "
                + &esc(&check)
                + &chip
                + &c::muted(" · ")
                + &c::link(
                    &ticket_url(&root, &ticket),
                    &esc(&display_id(&ticket)),
                    None,
                    "",
                )),
            &c::mono(&short(&first_bad)),
            None,
        ));
    }
    let mut claims = conn.prepare(
        "SELECT c.family, COALESCE(m.name, c.machine), c.expires_at
         FROM tip_claims c LEFT JOIN machines m ON m.id = c.machine
         WHERE c.commit_sha = ?1 AND c.expires_at > ?2 ORDER BY c.family, c.batch",
    )?;
    let claims = claims
        .query_map([newest, &now.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut seen_families: Vec<String> = Vec::new();
    for (family, machine, expires) in claims {
        if seen_families.contains(&family) {
            continue;
        }
        // A claim records when it lapses, not when it began, so the row shows the time left.
        rows.push(c::row(
            &(c::dot(Tone::Blue, "◷", None)
                + " "
                + &esc(&family)
                + &c::muted(&format!(" · {machine}"))),
            &format!("lapses in {}", esc(&left(now, &expires))),
            None,
        ));
        seen_families.push(family);
    }
    Ok(if rows.is_empty() {
        c::empty("Nothing holds master.")
    } else {
        c::rows(rows)
    })
}

/// The left card: whether `master` is held, for how long, and by what.
fn master_card(conn: &Connection, now: Timestamp) -> Result<(String, String), ReadError> {
    let (newer, verified) = read_tips(conn)?;
    let Some(verified) = verified else {
        return Ok((
            headline("No tip has been verified yet.", ""),
            card("master", "", &c::empty("No tip has been verified yet.")),
        ));
    };
    let blockers: Vec<&Tip> = newer
        .iter()
        .filter(|tip| tip.state != "superseded")
        .collect();
    let state = newer
        .first()
        .map_or(verified.state.as_str(), |tip| tip.state.as_str());
    let newest = newer
        .first()
        .map_or(verified.commit.as_str(), |tip| tip.commit.as_str());
    let lede = format!(
        "staging is {} commit{} ahead of master. Tip {} is {state}.",
        newer.len(),
        if newer.len() == 1 { "" } else { "s" },
        short(newest),
    );
    let held_for = blockers.last().map(|tip| age(now, Some(&tip.seen)));
    let (sentence, status) = match &held_for {
        Some(length) => (
            format!("master has been held for {length}"),
            c::dot(Tone::Red, "master held", None) + &c::muted(&format!(" · {length}")),
        ),
        None => (
            "master is current".to_owned(),
            c::dot(Tone::Green, "master current", None),
        ),
    };
    let held = held_by(conn, &blockers, newest, now)?;
    let body = format!(
        "<p>{status}</p><p class=\"c-checks-chart-sub\">{}</p><h4>Held by</h4>{held}",
        esc(&lede)
    );
    Ok((headline(&sentence, &lede), card("master", "", &body)))
}

/// A tip state's colour in the rounds chart: verified green, failed red, superseded muted.
fn round_colour(state: &str) -> Option<&'static str> {
    match tip_tone(state) {
        Tone::Green => Some("--tone-green"),
        Tone::Red => Some("--tone-red"),
        _ if state == "superseded" => Some("--tone-muted"),
        _ => None,
    }
}

/// The days from the window's first day to today, as `YYYY-MM-DD`.
fn days_of(window: &Window, now: Timestamp) -> Vec<String> {
    let mut days = Vec::new();
    let mut at = window.since;
    let today = now.day();
    loop {
        let day = at.day();
        let last = day >= today;
        days.push(day);
        if last {
            return days;
        }
        at = at.plus_seconds(86_400.0);
    }
}

/// The right card: tip rounds by day and state, and the counts of finished rounds.
fn rounds_card(
    conn: &Connection,
    window: &Window,
    now: Timestamp,
) -> Result<(String, i64, i64), ReadError> {
    let mut statement = conn.prepare(
        "SELECT substr(seen, 1, 10), state, COUNT(*) FROM tips WHERE seen >= ?1
         GROUP BY 1, 2",
    )?;
    let counts = statement
        .query_map([window.since.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let total = |state: &str| -> i64 {
        counts
            .iter()
            .filter(|(_, s, _)| s == state)
            .map(|(_, _, n)| n)
            .sum()
    };
    let (passed, failed) = (total("verified"), total("failed"));
    let finished = passed + failed;
    let days: Vec<(String, Vec<Segment>)> = days_of(window, now)
        .iter()
        .map(|day| {
            let segments = ["verified", "failed", "superseded"]
                .iter()
                .filter_map(|state| {
                    let n: i64 = counts
                        .iter()
                        .filter(|(d, s, _)| d == day && s == state)
                        .map(|(_, _, n)| n)
                        .sum();
                    let colour = round_colour(state)?;
                    (n > 0).then(|| {
                        (
                            n as f64,
                            colour,
                            format!("{} {state}: {n}", short_date(day)),
                        )
                    })
                })
                .collect();
            (short_date(day), segments)
        })
        .collect();
    let rows: Vec<Vec<String>> = days_of(window, now)
        .iter()
        .map(|day| {
            let n = |state: &str| -> i64 {
                counts
                    .iter()
                    .filter(|(d, s, _)| d == day && s == state)
                    .map(|(_, _, n)| n)
                    .sum()
            };
            vec![
                short_date(day),
                n("verified").to_string(),
                n("failed").to_string(),
                n("superseded").to_string(),
            ]
        })
        .collect();
    let body = if counts.is_empty() {
        c::empty("No tip round was recorded in this window.")
    } else {
        legend(&[
            ("Verified", "--tone-green"),
            ("Failed", "--tone-red"),
            ("Superseded", "--tone-muted"),
        ]) + &charts::columns(&days, 0.0)
            + &table(&["Day", "Verified", "Failed", "Superseded"], &rows)
    };
    let sentence = if finished == 0 {
        "No tip round has finished in this window".to_owned()
    } else {
        let percent = passed * 100 / finished;
        if percent >= 80 {
            format!("{percent}% of rounds that finished passed")
        } else {
            format!("Only {percent}% of rounds that finished passed ({passed} of {finished})")
        }
    };
    Ok((
        card(&sentence, "Tip rounds by day", &body),
        passed,
        finished,
    ))
}

/// One tile: its figure, its label and a line of detail under it.
fn tile(label: &str, figure: &str, detail: &str) -> String {
    format!(
        "<div class=\"c-checks-tile\"><div class=\"c-checks-tile-label\">{}</div>\
         <div class=\"c-checks-tile-figure\">{}</div><div class=\"c-checks-tile-detail\">{}</div></div>",
        esc(label),
        esc(figure),
        esc(detail)
    )
}

/// The five tiles for the window.
fn tiles(
    conn: &Connection,
    window: &Window,
    passed: i64,
    finished: i64,
) -> Result<String, ReadError> {
    let since = window.since.to_string();
    let cpu: f64 = conn.query_row(
        "SELECT COALESCE(SUM(cpu_s), 0) FROM records WHERE at >= ?1",
        [&since],
        |row| row.get(0),
    )?;
    let compiled: f64 = conn.query_row(
        "SELECT COALESCE(SUM(u.cpu_s), 0) FROM records r JOIN compile_units u ON u.record = r.id
         WHERE r.at >= ?1",
        [&since],
        |row| row.get(0),
    )?;
    let (flaky, flaky_checks): (i64, i64) = conn.query_row(
        "SELECT COUNT(*), COUNT(DISTINCT check_name) FROM flaky WHERE at >= ?1",
        [&since],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let open: i64 = conn.query_row(
        "SELECT COUNT(*) FROM regressions WHERE state IN ('open', 'reopened')",
        [],
        |row| row.get(0),
    )?;
    let bugs: i64 = conn.query_row(
        "SELECT COUNT(*) FROM check_fix_outcomes WHERE at > '' AND outcome = 'product'",
        [],
        |row| row.get(0),
    )?;
    let share = if cpu > 0.0 {
        format!("{:.0}%", compiled / cpu * 100.0)
    } else {
        "–".to_owned()
    };
    let passing = if finished > 0 {
        format!("{}%", passed * 100 / finished)
    } else {
        "–".to_owned()
    };
    Ok(format!(
        "<div class=\"c-checks-tiles\">{}{}{}{}{}</div>",
        tile(
            "Core-hours",
            &charts::number(cpu / 3600.0),
            "spent on commands"
        ),
        tile("Compiling", &share, "of that time"),
        tile(
            "Tip rounds passing",
            &passing,
            &format!("{passed} of {finished} finished")
        ),
        tile(
            "Flaky results",
            &flaky.to_string(),
            &format!(
                "in {flaky_checks} check{}",
                if flaky_checks == 1 { "" } else { "s" }
            )
        ),
        tile(
            "Open regressions",
            &open.to_string(),
            &format!("{bugs} bugs caught to date")
        ),
    ))
}

/// The section's fragment, served at `/checks/part/<section>`, for the days in `window`.
pub fn part(conn: &Connection, window: Window, now: Timestamp) -> Result<String, ReadError> {
    let (head, master) = master_card(conn, now)?;
    let (rounds, passed, finished) = rounds_card(conn, &window, now)?;
    let tiles = tiles(conn, &window, passed, finished)?;
    Ok(head + &format!("<div class=\"c-checks-cards\">{master}{rounds}</div>") + &tiles)
}
