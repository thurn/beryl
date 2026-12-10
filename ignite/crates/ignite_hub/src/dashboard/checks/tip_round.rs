//! The Checks page's "What does tip verification spend its time on?" section: what a tip round spends its time on: each phase's minutes summed over families, and one recent round drawn family by family over time.
// Every section's `part` has the same signature, so the page can dispatch to them by name; a
// section reads only the window's fields, which clippy would rather it borrowed.
#![allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
// Sections are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use std::collections::BTreeMap;

use rusqlite::Connection;

use ignite_core::time::Timestamp;
use ignite_core::tipround::{FamilySpan, SpanPhase, TipRound};
use ignite_store::hub::tip_rounds;

use super::charts::{self, Span, number};
use super::{Window, card, headline, legend, table};
use crate::dashboard::components as c;
use crate::dashboard::data::ReadError;

/// `ChecksAfter` is drawn as the colour of running checks at 40% opacity: those checks ran after
/// `master` had moved.
const AFTER_COLOUR: &str = "color-mix(in srgb, var(--act-run) 40%, transparent)";

/// The phases summed over families in `tip_rounds`, in the order the bar list shows them: the
/// label, the sentence's phrase for it and its colour.
const PHASES: [(&str, &str, &str); 4] = [
    ("Running checks", "running checks", "--act-run"),
    ("Building", "building", "--act-compile"),
    ("Waiting for cores", "waiting for cores", "--act-wait"),
    ("Listing checks", "listing checks", "--act-list"),
];

/// The label and colour of a span's phase.
fn phase_style(phase: SpanPhase) -> (&'static str, &'static str) {
    match phase {
        SpanPhase::Waiting => ("Waiting for cores", "--act-wait"),
        SpanPhase::Listing => ("Listing checks", "--act-list"),
        SpanPhase::Building => ("Building", "--act-compile"),
        SpanPhase::ChecksBefore => ("Running checks", "--act-run"),
        SpanPhase::ChecksAfter => ("Running checks after master moved", AFTER_COLOUR),
    }
}

/// The section's fragment, served at `/checks/part/<section>`, for the days in `window`.
pub fn part(conn: &Connection, window: Window, _now: Timestamp) -> Result<String, ReadError> {
    let mut select = conn.prepare_cached(
        "SELECT wall_s, checks_s, building_s, waiting_s, listing_s
         FROM tip_rounds WHERE at >= ?1",
    )?;
    let rounds: Vec<[f64; 5]> = select
        .query_map([window.since.to_string()], |row| {
            Ok([
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ])
        })?
        .collect::<Result<_, _>>()?;
    if rounds.is_empty() {
        return Ok(c::empty("No tip round is recorded for this window yet."));
    }
    let count = rounds.len() as f64;
    let mean = |column: usize| rounds.iter().map(|round| round[column]).sum::<f64>() / count;
    let wall = mean(0);
    // The means in `PHASES` order: checks, building, waiting, listing.
    let means = [mean(1), mean(2), mean(3), mean(4)];
    let largest = (0..PHASES.len())
        .max_by(|a, b| means[*a].total_cmp(&means[*b]))
        .unwrap_or(0);

    let sentence = format!(
        "A tip round takes {} minutes, and families spend most of it {}",
        number(wall / 60.0),
        PHASES[largest].1
    );
    let lede = format!(
        "{} {} in the last {} {}. Families run at once, so their minutes add up to more than \
         the round's length.",
        rounds.len(),
        if rounds.len() == 1 { "round" } else { "rounds" },
        window.days,
        if window.days == 1 { "day" } else { "days" },
    );

    let minutes = |seconds: f64| seconds / 60.0;
    let hover = |label: &str, seconds: f64| {
        format!(
            "{label}: {} minutes per round on average",
            number(minutes(seconds))
        )
    };
    let rows: Vec<(String, f64, String, &str)> = PHASES
        .iter()
        .zip(means)
        .map(|((label, _, colour), seconds)| {
            (
                (*label).to_owned(),
                minutes(seconds),
                hover(label, seconds),
                *colour,
            )
        })
        .collect();
    let bars = charts::bar_list_coloured(&rows, "min");
    let keys = legend(
        &PHASES
            .iter()
            .map(|(label, _, colour)| (*label, *colour))
            .collect::<Vec<_>>(),
    );
    let table_rows: Vec<Vec<String>> = rows
        .iter()
        .map(|(label, value, _, _)| vec![label.clone(), number(*value)])
        .collect();
    let left = card(
        "Minutes per round, summed over families",
        &format!(
            "Mean over {} · round length {} min",
            rows_count(&rounds),
            number(minutes(wall))
        ),
        &(bars + &keys + &table(&["Phase", "Minutes per round"], &table_rows)),
    );
    Ok(headline(&sentence, &lede)
        + "<div class=\"c-checks-cards\">"
        + &left
        + &timeline_card(conn, &window)?
        + "</div>")
}

/// "7 rounds" or "1 round".
fn rows_count(rounds: &[[f64; 5]]) -> String {
    format!(
        "{} {}",
        rounds.len(),
        if rounds.len() == 1 { "round" } else { "rounds" }
    )
}

/// The card of one round drawn family by family: the one `window.round` names, or the newest
/// that recorded spans.
fn timeline_card(conn: &Connection, window: &Window) -> Result<String, ReadError> {
    const TITLE: &str = "One round, family by family";
    let found = match window.round {
        Some(id) => tip_rounds::with_spans(conn, id)?,
        None => tip_rounds::newest_with_spans(conn)?,
    };
    let Some((id, round)) = found else {
        return Ok(card(
            TITLE,
            "",
            &c::empty("No round has recorded per-family times yet."),
        ));
    };
    let (previous, next) = tip_rounds::neighbours_with_spans(conn, id)?;
    let (lanes, marker) = lanes_of(&round);
    let chart = charts::lanes(&lanes, round.wall_s, marker);
    let keys = legend(&[
        ("Waiting for cores", "--act-wait"),
        ("Listing checks", "--act-list"),
        ("Building", "--act-compile"),
        ("Running checks", "--act-run"),
        ("After master moved", AFTER_COLOUR),
    ]);
    let commit = round.commit.to_string();
    let sub = format!(
        "{} · {} · {}",
        commit.chars().take(9).collect::<String>(),
        round.machine,
        round.at
    );
    let link = |target: Option<i64>, label: &str| match target {
        Some(target) => format!(
            "<a href=\"?days={}&amp;round={target}#tip-round\">{label}</a>",
            window.days
        ),
        None => format!("<span class=\"c-muted\">{label}</span>"),
    };
    let nav = format!(
        "<p class=\"c-checks-chart-sub\">{} · {}</p>",
        link(previous, "← Previous round"),
        link(next, "Next round →"),
    );
    let rows: Vec<Vec<String>> = round
        .spans
        .iter()
        .map(|span| {
            vec![
                span.family.clone(),
                phase_style(span.phase).0.to_owned(),
                number(span.start_s / 60.0),
                number(span.end_s / 60.0),
            ]
        })
        .collect();
    Ok(card(
        TITLE,
        &sub,
        &(nav + &chart + &keys + &table(&["Family", "Phase", "Start (min)", "End (min)"], &rows)),
    ))
}

/// One family's lane for [`charts::lanes`].
type Lane = (String, Vec<Span<'static>>);

/// The lanes of `round`, one per family ordered by the end of its last span, and the marker for
/// when `master` moved: the end of the last span of checks before it.
fn lanes_of(round: &TipRound) -> (Vec<Lane>, Option<(f64, String)>) {
    let mut by_family: BTreeMap<&str, Vec<&FamilySpan>> = BTreeMap::new();
    for span in &round.spans {
        by_family.entry(&span.family).or_default().push(span);
    }
    let mut lanes: Vec<(f64, String, Vec<Span<'static>>)> = by_family
        .into_iter()
        .map(|(family, spans)| {
            let end = spans.iter().map(|span| span.end_s).fold(0.0, f64::max);
            let marks = spans
                .iter()
                .map(|span| {
                    let (label, colour) = phase_style(span.phase);
                    (
                        span.start_s,
                        span.end_s,
                        colour,
                        format!(
                            "{family} · {label} · {}–{} min",
                            number(span.start_s / 60.0),
                            number(span.end_s / 60.0)
                        ),
                    )
                })
                .collect();
            (end, family.to_owned(), marks)
        })
        .collect();
    lanes.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let moves = round
        .spans
        .iter()
        .filter(|span| span.phase == SpanPhase::ChecksBefore)
        .map(|span| span.end_s)
        .fold(None, |best: Option<f64>, end| {
            Some(best.map_or(end, |b| b.max(end)))
        });
    let marker = moves.map(|end| (end, format!("master moves · {} min", number(end / 60.0))));
    (
        lanes
            .into_iter()
            .map(|(_, family, marks)| (family, marks))
            .collect(),
        marker,
    )
}
