//! The Checks page against a seeded hub database: its address and navigation entry, the window
//! control, a placeholder for every section, each section's fragment, and the chart helpers the
//! sections draw with.

use rusqlite::Connection;

use ignite_core::time::Timestamp;
use ignite_hub::dashboard::checks::charts::{self, Point, StackRow};
use ignite_hub::dashboard::checks::{SECTIONS, Window, table};
use ignite_hub::dashboard::serve::serve;
use ignite_hub::routes::{Request, Response};
use ignite_store::hub;

const NOW: &str = "2026-12-09T15:24:00.000Z";

fn get(conn: &Connection, path: &str, query: &[(&str, &str)]) -> Response {
    let request = Request {
        method: "GET".to_owned(),
        path: path.to_owned(),
        query: query
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    serve(conn, &request, "proj", Timestamp::parse(NOW).unwrap()).expect("a dashboard route")
}

fn text(conn: &Connection, path: &str, query: &[(&str, &str)]) -> String {
    let response = get(conn, path, query);
    assert_eq!(response.status, 200, "{path}");
    String::from_utf8(response.body).unwrap()
}

/// The text of every `<title>` element in `html`, in order.
fn titles(html: &str) -> Vec<String> {
    html.split("<title>")
        .skip(1)
        .filter_map(|rest| {
            rest.split_once("</title>")
                .map(|(title, _)| title.to_owned())
        })
        .collect()
}

#[test]
fn the_page_has_its_navigation_entry_window_control_and_every_section() {
    let conn = hub::open_in_memory().unwrap();
    let page = text(&conn, "/checks", &[]);
    assert!(page.contains("href=\"/checks\">Checks</a>"), "{page}");
    let tips = page.find(">Tips</a>").unwrap();
    let checks = page.find(">Checks</a>").unwrap();
    assert!(tips < checks, "the entry comes after Tips");
    for (id, question, _) in SECTIONS {
        assert!(page.contains(&format!("id=\"{id}\"")), "section {id}");
        assert!(
            page.contains(&format!("data-include=\"/checks/part/{id}?days=7\"")),
            "section {id} loads its fragment"
        );
        assert!(
            page.contains(&question.replace('\'', "&#x27;")),
            "{question}"
        );
    }
    for id in [
        "now",
        "time",
        "tip-round",
        "inventory",
        "value",
        "flaky",
        "slow",
    ] {
        assert!(
            SECTIONS.iter().any(|(section, _, _)| *section == id),
            "{id}"
        );
    }
    assert!(
        page.contains("Dec 2 – Dec 9"),
        "the dates the window covers"
    );
    assert!(
        page.contains("href=\"/checks?days=7\" aria-current=\"true\">7 days</a>"),
        "{page}"
    );
    assert!(page.contains("href=\"/checks?days=30\">30 days</a>"));
    assert!(
        text(&conn, "/fleet", &[]).contains("href=\"/checks\">Checks</a>"),
        "every page's navigation links it"
    );
}

#[test]
fn the_window_is_one_seven_or_thirty_days_and_keeps_other_parameters() {
    let now = Timestamp::parse(NOW).unwrap();
    assert_eq!(Window::parse(Some("30"), now).days, 30);
    assert_eq!(Window::parse(Some("1"), now).since_day, "2026-12-08");
    for other in [None, Some("3"), Some("x"), Some("-1")] {
        assert_eq!(Window::parse(other, now).days, 7, "{other:?}");
    }
    let conn = hub::open_in_memory().unwrap();
    let page = text(&conn, "/checks", &[("days", "30"), ("sort", "cost")]);
    assert!(page.contains("Nov 9 – Dec 9"), "{page}");
    assert!(page.contains("data-include=\"/checks/part/slow?days=30\""));
    assert!(
        page.contains("href=\"/checks?sort=cost&amp;days=1\">24 h</a>"),
        "{page}"
    );
}

#[test]
fn every_section_fragment_answers_and_an_unknown_one_is_not_found() {
    let conn = hub::open_in_memory().unwrap();
    for (id, _, _) in SECTIONS {
        let part = text(&conn, &format!("/checks/part/{id}"), &[("days", "7")]);
        assert!(part.contains("c-empty"), "{id}: {part}");
    }
    assert_eq!(get(&conn, "/checks/part/nothing", &[]).status, 404);
    let family = text(&conn, "/checks/client-test", &[]);
    assert!(
        family.contains("<h1 class=\"c-title\">client-test</h1>"),
        "{family}"
    );
    assert!(
        family.contains("href=\"/checks/client-test?days=1\""),
        "{family}"
    );
}

#[test]
fn chart_helpers_draw_every_mark_with_its_hover_text() {
    let bars = charts::bar_list(
        &[
            ("first".to_owned(), 112.8, "first: 112.8 h".to_owned()),
            ("second".to_owned(), 8.25, "second: 8.3 h".to_owned()),
        ],
        "--act-compile",
        "h",
    );
    assert_eq!(titles(&bars), ["first: 112.8 h", "second: 8.3 h"]);
    assert!(
        bars.contains(">113 h</text>") && bars.contains(">8.2 h</text>"),
        "{bars}"
    );
    assert!(bars.contains("fill:var(--act-compile)"));

    let rows = charts::stacked_rows(
        &[StackRow {
            label: "Landing".to_owned(),
            sublabel: "ignite land".to_owned(),
            segments: vec![
                (452.0, "--act-compile", "Landing · Compiling".to_owned()),
                (0.0, "--act-run", "never drawn".to_owned()),
                (311.2, "--act-other", "Landing · Other".to_owned()),
            ],
        }],
        1400.0,
        "core-h",
    );
    assert_eq!(titles(&rows), ["Landing · Compiling", "Landing · Other"]);
    assert!(
        rows.contains(">763</text>") && rows.contains(">1,500 core-h</text>"),
        "{rows}"
    );

    let whole = charts::segmented(
        &[
            ("Compiling".to_owned(), 1660.0, "--act-compile"),
            ("Running checks".to_owned(), 1301.0, "--act-run"),
            ("Other".to_owned(), 15.0, "--act-other"),
        ],
        true,
    );
    assert_eq!(
        titles(&whole),
        [
            "Compiling\n1,660 · 56%",
            "Running checks\n1,301 · 44%",
            "Other\n15 · 1%"
        ]
    );
    assert!(whole.contains(">Compiling · 56%</span>") && !whole.contains(">Other ·"));
    assert!(!charts::segmented(&[("A".to_owned(), 1.0, "--act-run")], false).contains("<span"));

    let days = charts::columns(
        &[
            (
                "Dec 1".to_owned(),
                vec![(23.0, "--tone-green", "Dec 1 verified".to_owned())],
            ),
            (
                "Dec 2".to_owned(),
                vec![
                    (16.0, "--tone-green", "Dec 2 verified".to_owned()),
                    (16.0, "--tone-red", "Dec 2 failed".to_owned()),
                ],
            ),
        ],
        0.0,
    );
    assert_eq!(
        titles(&days),
        ["Dec 1 verified", "Dec 2 verified", "Dec 2 failed"]
    );
    assert!(days.contains(">Dec 2</text>"));

    let strip = charts::dot_strip(
        &["2026-12-01".to_owned(), "2026-12-02".to_owned()],
        &[("2026-12-02".to_owned(), 3), ("2026-11-01".to_owned(), 9)],
    );
    assert_eq!(titles(&strip), ["2026-12-02: 3"]);

    assert_eq!(
        titles(&charts::spark(&[3.0, 9.0, 4.0])),
        ["3 values, the last 4.0"]
    );
    assert!(charts::spark(&[7.0]).contains("<circle"));
    assert!(!charts::spark(&[7.0]).contains("<polyline"));
    assert!(charts::spark(&[]).is_empty());

    let round = charts::lanes(
        &[(
            "rust".to_owned(),
            vec![
                (0.0, 18.0, "--act-wait", "rust · Waiting".to_owned()),
                (36.0, 204.0, "--act-compile", "rust · Building".to_owned()),
            ],
        )],
        720.0,
        Some((438.0, "master moves · 7.3 min".to_owned())),
    );
    assert_eq!(titles(&round), ["rust · Waiting", "rust · Building"]);
    assert!(round.contains(">master moves · 7.3 min</text>") && round.contains(" min</text>"));
}

#[test]
fn the_scatter_marks_costly_points_that_caught_nothing_and_keeps_labels_apart() {
    let point = |label: &str, x: f64, y: f64| Point {
        label: label.to_owned(),
        x,
        y,
        count: 100.0,
        title: format!("{label}: {x} core-h, {y} bugs"),
    };
    let chart = charts::scatter_log(
        &[
            point("cheap", 5.0, 40.0),
            point("costly", 300.0, 0.0),
            point("twin-a", 50.0, 10.0),
            point("twin-b", 50.0, 10.0),
            point("idle", 2.0, 0.0),
        ],
        "core-hours per week (log scale) →",
        "bugs caught (log scale) ↑",
    );
    assert_eq!(
        titles(&chart),
        [
            "cheap: 5 core-h, 40 bugs",
            "costly: 300 core-h, 0 bugs",
            "twin-a: 50 core-h, 10 bugs",
            "twin-b: 50 core-h, 10 bugs",
            "idle: 2 core-h, 0 bugs",
        ]
    );
    assert!(chart.contains("c-chart-band"));
    // Only the point past the median cost on the zero row is red.
    assert_eq!(chart.matches("fill:var(--tone-red)").count(), 1, "{chart}");
    let label_at = |name: &str| {
        let end = chart.find(&format!(">{name}</text>")).unwrap();
        let start = chart[..end].rfind("<text").unwrap();
        chart[start..end].to_owned()
    };
    assert_ne!(
        label_at("twin-a"),
        label_at("twin-b"),
        "coincident labels move apart"
    );
}

#[test]
fn a_chart_table_holds_its_numbers_with_numeric_columns_aligned() {
    let table = table(
        &["Family", "Core-hours", "Bugs caught"],
        &[
            vec!["oracle".to_owned(), charts::number(1659.6), "96".to_owned()],
            vec!["script".to_owned(), charts::number(8.27), "–".to_owned()],
        ],
    );
    assert!(table.contains("<summary>Table</summary>"));
    assert!(
        table.contains(
            "<tr><td>oracle</td><td class=\"c-num\">1,660</td><td class=\"c-num\">96</td></tr>"
        ),
        "{table}"
    );
    assert!(table.contains("<td class=\"c-num\">8.3</td><td class=\"c-num\">–</td>"));
    assert!(table.contains("<th>Family</th><th class=\"c-num\">Core-hours</th>"));
}
