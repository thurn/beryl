//! The `efficiency` page: whether the fleet as a whole is getting more efficient with CPU and
//! with model tokens. The hub's machine runs the efficiency dashboard's fleet report after each
//! export and posts it as one `metrics` row from the source
//! [`ignite_store::hub::metrics::FLEET_SOURCE`] (`ignite_daemon::metrics`). This page draws the
//! latest such row and computes nothing: every number is the report's own.
//!
//! The report holds a few metrics, each a daily series of trailing 7-day values with its latest
//! value, its change since 7 days earlier and the weekly change below which a move is noise.
//! `/efficiency` shows a card per metric with a small trend line; `/efficiency/<metric>` shows
//! one metric's definition, a chart of its whole trend and its value every seventh day.
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use ignite_core::time::Timestamp;
use ignite_store::hub::metrics::FLEET_SOURCE;

use super::attention::{age, frame};
use super::components::{self as c, PageOptions, esc};
use super::data::ReadError;

/// The page's path after the dashboard root.
pub(crate) const PATH: &str = "efficiency";

/// How old the report may be before the page says it is stale: the hub's machine posts one
/// after every export, which is many times a day while sessions run.
const STALE_SECONDS: f64 = 2.0 * 86_400.0;

/// The chart's value axis has about this many gridlines, at round steps.
const TICKS: f64 = 4.0;

/// One point of a metric's series.
struct Point {
    at: String,
    value: f64,
}

/// One metric as the report holds it.
struct Metric {
    name: String,
    title: String,
    unit: String,
    digits: usize,
    about: String,
    noise: Option<f64>,
    reference: Option<f64>,
    latest: Option<f64>,
    change: Option<f64>,
    points: Vec<Point>,
}

impl Metric {
    fn read(value: &Value) -> Option<Metric> {
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
        let points = value["points"]
            .as_array()?
            .iter()
            .filter_map(|p| {
                Some(Point {
                    at: p["at"].as_str()?.chars().take(10).collect(),
                    value: p["value"].as_f64()?,
                })
            })
            .collect();
        Some(Metric {
            name: value["name"].as_str()?.to_owned(),
            title: text("title"),
            unit: text("unit"),
            digits: value["digits"]
                .as_u64()
                .and_then(|d| usize::try_from(d).ok())
                .unwrap_or(1),
            about: text("about"),
            noise: value["noise_percent"].as_f64(),
            reference: value["reference"].as_f64(),
            latest: value["latest"].as_f64(),
            change: value["change_percent"].as_f64(),
            points,
        })
    }

    /// A value with the metric's digits and unit: `$3.10`, `71.6 T instr`, `141.3`.
    fn shown(&self, value: Option<f64>) -> String {
        let Some(value) = value else {
            return "–".to_owned();
        };
        let figure = format!("{value:.*}", self.digits);
        match self.unit.as_str() {
            "$" => format!("${figure}"),
            "" => figure,
            unit => format!("{figure} {unit}"),
        }
    }

    /// The change on the week, and whether it is beyond the metric's noise level.
    fn change_line(&self) -> String {
        let Some(change) = self.change else {
            return "<span class=\"c-eff-change\">no week before</span>".to_owned();
        };
        let (class, note) = match self.noise {
            Some(noise) if change.abs() >= noise => (" c-eff-beyond", " · beyond noise".to_owned()),
            Some(noise) => ("", format!(" · within noise (±{noise:.0}%)")),
            None => ("", String::new()),
        };
        format!("<span class=\"c-eff-change{class}\">{change:+.1}% on the week{note}</span>")
    }
}

/// The latest fleet report and when it arrived, if any machine has posted one.
fn latest(conn: &Connection) -> Result<Option<(Value, String)>, ReadError> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT data, at FROM metrics WHERE source = ?1 ORDER BY at DESC LIMIT 1",
            params![FLEET_SOURCE],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(data, at)| Some((serde_json::from_str(&data).ok()?, at))))
}

/// The page at `/efficiency`, or one metric's page when `metric` is given. `None` when the
/// metric is not in the latest report.
pub(crate) fn options(
    conn: &Connection,
    root: &str,
    seq: &str,
    now: Timestamp,
    metric: Option<&str>,
) -> Result<Option<PageOptions>, ReadError> {
    let sub = "Whether the fleet is getting more efficient with CPU and model tokens, each \
               value covering the 7 days before its date.";
    let Some((report, at)) = latest(conn)? else {
        if metric.is_some() {
            return Ok(None);
        }
        let body = c::empty(
            "No fleet report yet. The hub's machine posts one after each efficiency export.",
        );
        return Ok(Some(frame(root, seq, PATH, sub, &body)));
    };
    let metrics: Vec<Metric> = report["metrics"]
        .as_array()
        .map(|all| all.iter().filter_map(Metric::read).collect())
        .unwrap_or_default();
    let posted = Timestamp::parse(&at).ok();
    let stale = posted.is_some_and(|then| now.seconds_since(then) > STALE_SECONDS);
    let note = format!(
        "<p class=\"c-muted{}\">Report posted {} ago{}.</p>",
        if stale { " c-eff-stale" } else { "" },
        esc(&age(now, Some(&at))),
        if stale {
            ", so the values may be out of date"
        } else {
            ""
        }
    );
    let Some(name) = metric else {
        let cards = metrics.iter().map(|m| card(root, m));
        return Ok(Some(frame(root, seq, PATH, sub, &(note + &c::grid(cards)))));
    };
    let Some(m) = metrics.iter().find(|m| m.name == name) else {
        return Ok(None);
    };
    let body = format!(
        "{note}<p class=\"c-eff-about\">{}</p>\
         <div class=\"c-eff-headline\"><span class=\"c-eff-value\">{}</span>{}</div>{}{}",
        esc(&m.about),
        esc(&m.shown(m.latest)),
        m.change_line(),
        chart(m),
        weekly(m)
    );
    let mut options = frame(root, seq, PATH, &m.title, &body);
    options.title = format!("{} · {}", m.title, options.title);
    options.crumbs.pop();
    options
        .crumbs
        .push(("Efficiency".to_owned(), Some(format!("{root}{PATH}"))));
    options.crumbs.push((m.title.clone(), None));
    Ok(Some(options))
}

/// A metric's card: its title, latest value, change on the week and a small trend line.
fn card(root: &str, m: &Metric) -> String {
    let body = format!(
        "<div class=\"c-card-top\">{}</div><span class=\"c-eff-value\">{}</span>{}{}",
        esc(&m.title),
        esc(&m.shown(m.latest)),
        m.change_line(),
        sparkline(m)
    );
    c::card(&format!("{root}{PATH}/{}", m.name), &body, None)
}

/// The points of a line through `values` in a box 100 wide and `height` high.
fn line(values: &[f64], low: f64, high: f64, height: f64) -> String {
    let span = if high > low { high - low } else { 1.0 };
    let last = values.len().saturating_sub(1).max(1);
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = 100.0 * index(i) / index(last);
            let y = height * (high - v) / span;
            format!("{x:.2},{y:.2}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A position along a series as a coordinate.
fn index(i: usize) -> f64 {
    f64::from(u32::try_from(i).unwrap_or(u32::MAX))
}

fn sparkline(m: &Metric) -> String {
    let values: Vec<f64> = m.points.iter().map(|p| p.value).collect();
    if values.len() < 2 {
        return String::new();
    }
    let (low, high) = bounds(&values);
    format!(
        "<svg class=\"c-eff-spark\" viewBox=\"0 -2 100 34\" preserveAspectRatio=\"none\" \
         aria-hidden=\"true\"><polyline points=\"{}\" vector-effect=\"non-scaling-stroke\"/>\
         </svg>",
        line(&values, low, high, 30.0)
    )
}

fn bounds(values: &[f64]) -> (f64, f64) {
    values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(*v), hi.max(*v))
        })
}

/// Round gridline values spanning `low` to `high`: steps of 1, 2, 2.5 or 5 times a power of ten.
fn ticks(low: f64, high: f64) -> Vec<f64> {
    let raw = if high > low {
        (high - low) / TICKS
    } else {
        1.0
    };
    let power = 10_f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|m| m * power)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * power);
    let first = (low / step).floor() * step;
    let mut found = vec![first];
    while *found.last().unwrap_or(&high) < high - 1e-9 {
        let next = first + step * index(found.len());
        found.push(next);
    }
    found
}

/// The metric's whole trend: a line through each day's value over round gridlines, a dashed
/// line at its reference, the first, middle and last dates, and each point's date and value on
/// hover. The line stretches to the page's width; its labels are text in the page, so they
/// keep their size on a narrow screen.
fn chart(m: &Metric) -> String {
    let values: Vec<f64> = m.points.iter().map(|p| p.value).collect();
    if values.len() < 2 {
        return c::empty("Not enough days of reports to draw a trend.");
    }
    let mut scale = values.clone();
    scale.extend(m.reference);
    let (low, high) = bounds(&scale);
    let lines_at = ticks(low, high);
    let low = lines_at[0];
    let high = *lines_at.last().unwrap_or(&high);
    let span = if high > low { high - low } else { 1.0 };
    let y = |v: f64| 100.0 * (high - v) / span;
    let last = values.len() - 1;
    let x = |i: usize| 100.0 * index(i) / index(last);
    let whole = lines_at.iter().all(|v| v.fract() == 0.0);
    let grid: String = lines_at
        .iter()
        .map(|v| {
            format!(
                "<line class=\"c-eff-grid\" x1=\"0\" x2=\"100\" y1=\"{0:.2}\" y2=\"{0:.2}\" \
                 vector-effect=\"non-scaling-stroke\"/>",
                y(*v)
            )
        })
        .collect();
    let labels: String = lines_at
        .iter()
        .map(|v| {
            let digits = if whole { 0 } else { m.digits };
            format!("<span style=\"top:{:.2}%\">{v:.digits$}</span>", y(*v))
        })
        .collect();
    let reference = m.reference.map_or_else(String::new, |r| {
        format!(
            "<line class=\"c-eff-ref\" x1=\"0\" x2=\"100\" y1=\"{0:.2}\" y2=\"{0:.2}\" \
             vector-effect=\"non-scaling-stroke\"/>",
            y(r)
        )
    });
    let dates: String = [(0, "first"), (last / 2, "mid"), (last, "last")]
        .iter()
        .map(|(i, place)| {
            format!(
                "<span class=\"c-eff-{place}\" style=\"left:{:.2}%\">{}</span>",
                x(*i),
                esc(&m.points[*i].at)
            )
        })
        .collect();
    // A point is a line of no length with a round cap, so that it stays round however far the
    // chart is stretched; a wider transparent one under it is what the pointer finds.
    let dots: String = m
        .points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            format!(
                "<g class=\"c-eff-point\"><title>{}: {}</title>\
                 <line class=\"c-eff-hit\" x1=\"{px:.2}\" x2=\"{px:.2}\" y1=\"{py:.2}\" \
                 y2=\"{py:.2}\" vector-effect=\"non-scaling-stroke\"/>\
                 <line class=\"c-eff-dot\" x1=\"{px:.2}\" x2=\"{px:.2}\" y1=\"{py:.2}\" \
                 y2=\"{py:.2}\" vector-effect=\"non-scaling-stroke\"/></g>",
                esc(&p.at),
                esc(&m.shown(Some(p.value))),
                px = x(i),
                py = y(p.value),
            )
        })
        .collect();
    format!(
        "<div class=\"c-eff-chart\" role=\"img\" aria-label=\"{} by day\">\
         <div class=\"c-eff-ylabels\">{labels}</div><div class=\"c-eff-plot\">\
         <svg viewBox=\"0 0 100 100\" preserveAspectRatio=\"none\">{grid}{reference}\
         <polyline points=\"{}\" vector-effect=\"non-scaling-stroke\"/>{dots}</svg>\
         <div class=\"c-eff-xlabels\">{dates}</div></div></div>",
        esc(&m.title),
        line(&values, low, high, 100.0)
    )
}

/// The value every seventh day, newest first, so that its weeks do not overlap.
fn weekly(m: &Metric) -> String {
    let rows = m
        .points
        .iter()
        .rev()
        .step_by(7)
        .map(|p| c::row(&esc(&p.at), &esc(&m.shown(Some(p.value))), None));
    c::subsection("Week ending", &c::rows(rows), None, 2)
}
