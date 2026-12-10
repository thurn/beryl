//! The `checks` page: is anything holding `master`, where build and check time goes, what a tip
//! round spends its time on, which checks run where and whether they catch bugs, what is flaky
//! and what is slow, over a window of the last 1, 7 or 30 days.
//!
//! The page itself holds only the title, the window control and one placeholder per section.
//! Each section is a fragment at `/checks/part/<section>?days=N` that the script loads after the
//! page shows (`c::include`), so one slow query never holds up the rest. A section's fragment
//! starts with its headline sentence, the answer to the question in its eyebrow, and follows it
//! with charts from [`charts`], each with a table of the same numbers under it.
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

pub mod catches;
pub mod charts;
pub mod family;
pub mod flaky;
pub mod inventory;
pub mod now;
pub mod slow;
pub mod time;
pub mod tip_round;
pub mod value;

use rusqlite::Connection;

use ignite_core::time::Timestamp;

use super::attention::{frame, nav};
use super::components::{self as c, PageOptions, esc};
use super::data::ReadError;
use super::references::percent_encode;

/// The page's path after the dashboard root.
pub(crate) const PATH: &str = "checks";

/// The windows the page offers, in days, with their labels on the control.
const WINDOWS: [(u32, &str); 3] = [(1, "24 h"), (7, "7 days"), (30, "30 days")];

/// The window a page shows when the address names no other.
const DEFAULT_DAYS: u32 = 7;

/// The days a page covers: the last `days` days up to now.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub days: u32,
    /// The window's first moment.
    pub since: Timestamp,
    /// The UTC date of `since`, as `YYYY-MM-DD`, for tables keyed by day.
    pub since_day: String,
    /// The column the request's `sort` parameter names, for a section with a sortable table.
    pub sort: Option<String>,
    /// The tip round whose timeline the `tip-round` section draws, from the `round` parameter.
    pub round: Option<i64>,
    /// `[tip] billions` from `ignite.toml`, the tip round's budget in billions of instructions,
    /// which the slow section measures a check's cost against. `None` when the hub has none.
    pub tip_billions: Option<f64>,
    /// The GitHub repository that receives landings, which the lists of bugs caught link
    /// commits to. `None` when the hub found none.
    pub github: Option<String>,
}

impl Window {
    /// The window that the `days` query parameter names: 1, 7 or 30, and 7 for anything else.
    pub fn parse(days: Option<&str>, now: Timestamp) -> Window {
        let days = days
            .and_then(|days| days.parse::<u32>().ok())
            .filter(|days| WINDOWS.iter().any(|(offered, _)| offered == days))
            .unwrap_or(DEFAULT_DAYS);
        let since = now.plus_seconds(-f64::from(days) * 86_400.0);
        Window {
            days,
            since,
            since_day: since.day(),
            sort: None,
            round: None,
            tip_billions: None,
            github: None,
        }
    }

    /// The same window with the table order that the request's `sort` parameter names.
    #[must_use]
    pub fn with_sort(self, sort: Option<&str>) -> Window {
        Window {
            sort: sort.map(str::to_owned),
            ..self
        }
    }
}

impl Window {
    /// The same window with the hub's tip budget in billions of instructions.
    #[must_use]
    pub fn with_tip_billions(self, tip_billions: Option<f64>) -> Window {
        Window {
            tip_billions,
            ..self
        }
    }

    /// The same window linking commits to the GitHub repository `github`.
    #[must_use]
    pub fn with_github(self, github: Option<&str>) -> Window {
        Window {
            github: github.map(str::to_owned),
            ..self
        }
    }

    /// The same window showing the round that the request's `round` parameter names.
    #[must_use]
    pub fn with_round(self, round: Option<&str>) -> Window {
        Window {
            round: round.and_then(|round| round.parse().ok()),
            ..self
        }
    }
}

/// A section's fragment builder.
type Part = fn(&Connection, Window, Timestamp) -> Result<String, ReadError>;

/// The page's sections in order: each one's id, which is also its fragment's name, the question
/// it answers and the function that builds its fragment.
pub const SECTIONS: [(&str, &str, Part); 7] = [
    ("now", "Is anything blocking master?", now::part),
    ("time", "Where does the time go?", time::part),
    (
        "tip-round",
        "What does tip verification spend its time on?",
        tip_round::part,
    ),
    (
        "inventory",
        "Which checks run where, and are they worth it?",
        inventory::part,
    ),
    (
        "value",
        "Which checks catch bugs for what they cost?",
        value::part,
    ),
    ("flaky", "What's flaky?", flaky::part),
    ("slow", "What's slow?", slow::part),
];

/// The fragment of the section `section` for `window`, or `None` when no section has that id.
pub(crate) fn part(
    conn: &Connection,
    section: &str,
    window: Window,
    now: Timestamp,
) -> Option<Result<String, ReadError>> {
    SECTIONS
        .iter()
        .find(|(id, _, _)| *id == section)
        .map(|(_, _, build)| build(conn, window, now))
}

/// A date `YYYY-MM-DD` as "Dec 9".
fn short_date(day: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = day
        .get(5..7)
        .and_then(|month| month.parse::<usize>().ok())
        .and_then(|month| MONTHS.get(month.wrapping_sub(1)));
    let date = day.get(8..10).and_then(|date| date.parse::<u32>().ok());
    match (month, date) {
        (Some(month), Some(date)) => format!("{month} {date}"),
        _ => day.to_owned(),
    }
}

/// The segmented control that switches the window, as links to `path` that keep every other
/// parameter of the request's `query`.
fn window_control(path: &str, query: &[(String, String)], window: &Window) -> String {
    let links: String = WINDOWS
        .iter()
        .map(|(days, label)| {
            let mut pairs: Vec<String> = query
                .iter()
                .filter(|(key, _)| key != "days" && key != "fragment")
                .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
                .collect();
            pairs.push(format!("days={days}"));
            let current = if *days == window.days {
                " aria-current=\"true\""
            } else {
                ""
            };
            format!(
                "<a href=\"{}?{}\"{current}>{label}</a>",
                esc(path),
                esc(&pairs.join("&"))
            )
        })
        .collect();
    format!("<nav class=\"c-segmented c-checks-window\" aria-label=\"Window\">{links}</nav>")
}

/// The title row: the page's name, the dates the window covers and the window control.
fn head(title: &str, control: &str, window: &Window, now: Timestamp) -> String {
    let stamp = now.to_string();
    let clock = stamp.get(11..16).unwrap_or_default();
    format!(
        "<div class=\"c-checks-head\"><div class=\"c-titleblock\"><h1 class=\"c-title\">{}</h1>\
         <p class=\"c-subtitle\">{} – {} · hub data as of {clock} UTC</p></div>{control}</div>",
        esc(title),
        short_date(&window.since_day),
        short_date(&now.day()),
    )
}

/// The page at `/checks` for `window`. `query` is the request's, whose other parameters the
/// window control keeps.
pub(crate) fn options(
    root: &str,
    seq: &str,
    query: &[(String, String)],
    window: &Window,
    now: Timestamp,
) -> PageOptions {
    let path = format!("{root}{PATH}");
    // The inventory table's order is part of its fragment's address, so its sort links, which
    // reload the page with `sort`, change what the fragment shows.
    let sort = query
        .iter()
        .find(|(key, _)| key == "sort")
        .map(|(_, value)| format!("&sort={}", percent_encode(value)))
        .unwrap_or_default();
    // Likewise the tip-round section's timeline is of the round that `round` names.
    let round = query
        .iter()
        .find(|(key, value)| key == "round" && value.parse::<i64>().is_ok())
        .map(|(_, value)| format!("&round={}", percent_encode(value)))
        .unwrap_or_default();
    let sections: String = SECTIONS
        .iter()
        .map(|(id, question, _)| {
            let sort = match *id {
                "inventory" => sort.as_str(),
                "tip-round" => round.as_str(),
                _ => "",
            };
            format!(
                "<section class=\"c-checks-section\" id=\"{id}\">\
                 <div class=\"c-eyebrow\">{}</div>{}</section>",
                esc(question),
                c::include(
                    &format!("{path}/part/{id}?days={}{sort}", window.days),
                    "This section could not be loaded.",
                    4
                )
            )
        })
        .collect();
    let mut options = frame(root, seq, PATH, "", "");
    options.body =
        head("Checks", &window_control(&path, query, window), window, now) + &nav(root) + &sections;
    options
}

/// The page of the check family `family` at `/checks/<family>`.
pub(crate) fn family_options(
    conn: &Connection,
    (root, seq): (&str, &str),
    family: &str,
    query: &[(String, String)],
    window: Window,
    now: Timestamp,
) -> Result<PageOptions, ReadError> {
    let path = format!("{root}{PATH}/{}", percent_encode(family));
    let control = window_control(&path, query, &window);
    let title = head(family, &control, &window, now);
    let body = family::part(conn, family, window, now)?;
    let mut options = frame(root, seq, PATH, "", "");
    options.title = format!("{family} · {}", options.title);
    options.crumbs.pop();
    options
        .crumbs
        .push(("Checks".to_owned(), Some(format!("{root}{PATH}"))));
    options.crumbs.push((family.to_owned(), None));
    options.body = title + &nav(root) + &body;
    Ok(options)
}

/// A section's answer: its headline sentence and the one line under it.
pub fn headline(sentence: &str, lede: &str) -> String {
    let lede = if lede.is_empty() {
        String::new()
    } else {
        format!("<p class=\"c-checks-lede\">{}</p>", esc(lede))
    };
    format!(
        "<h2 class=\"c-checks-headline\">{}</h2>{lede}",
        esc(sentence)
    )
}

/// A panel holding one chart: its title, the line under the title and the chart's HTML.
pub fn card(title: &str, sub: &str, body: &str) -> String {
    let sub = if sub.is_empty() {
        String::new()
    } else {
        format!("<p class=\"c-checks-chart-sub\">{}</p>", esc(sub))
    };
    format!(
        "<div class=\"c-checks-card\"><h3 class=\"c-checks-chart-title\">{}</h3>{sub}{body}</div>",
        esc(title)
    )
}

/// A row of colour keys, each a label and the colour (a custom property such as
/// `--act-compile`, or any CSS colour) it stands for.
pub fn legend(items: &[(&str, &str)]) -> String {
    let keys: String = items
        .iter()
        .map(|(label, colour)| {
            format!(
                "<span><i style=\"background:{}\"></i>{}</span>",
                esc(&charts::paint(colour)),
                esc(label)
            )
        })
        .collect();
    format!("<div class=\"c-checks-legend\">{keys}</div>")
}

/// The table of a chart's numbers, in a disclosure labelled "Table" to go under the chart. A
/// column whose cells are all numbers (or "–" for none) is right-aligned.
pub fn table(head: &[&str], rows: &[Vec<String>]) -> String {
    let numeric: Vec<bool> = (0..head.len())
        .map(|column| {
            let mut cells = rows
                .iter()
                .filter_map(|row| row.get(column))
                .filter(|cell| !cell.is_empty() && *cell != "–" && *cell != "—")
                .peekable();
            cells.peek().is_some()
                && cells.all(|cell| {
                    cell.trim_start_matches(['-', '+', '×'])
                        .starts_with(|ch: char| ch.is_ascii_digit())
                })
        })
        .collect();
    let class = |column: usize| {
        if numeric.get(column).copied().unwrap_or(false) {
            " class=\"c-num\""
        } else {
            ""
        }
    };
    let header: String = head
        .iter()
        .enumerate()
        .map(|(i, name)| format!("<th{}>{}</th>", class(i), esc(name)))
        .collect();
    let body: String = rows
        .iter()
        .map(|row| {
            let cells: String = row
                .iter()
                .enumerate()
                .map(|(i, cell)| format!("<td{}>{}</td>", class(i), esc(cell)))
                .collect();
            format!("<tr>{cells}</tr>")
        })
        .collect();
    c::disclosure(
        "Table",
        &format!(
            "<div class=\"c-table\"><table class=\"c-checks-table\"><thead><tr>{header}</tr></thead>\
             <tbody>{body}</tbody></table></div>"
        ),
        false,
    )
}
