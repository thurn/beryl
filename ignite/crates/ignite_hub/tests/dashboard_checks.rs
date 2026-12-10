//! The Checks page against a seeded hub database: its address and navigation entry, the window
//! control, a placeholder for every section, each section's fragment, and the chart helpers the
//! sections draw with.

use rusqlite::Connection;

use ignite_core::ids::{Commit, MachineId};
use ignite_core::time::Timestamp;
use ignite_core::tipround::{FamilySpan, SpanPhase, TipRound};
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

/// Five families over the week to `NOW`: `alpha` finds most bugs, `bravo` spends 20 core-hours
/// a week and finds none, `charlie` is cheap per bug, `delta` is dear per bug, and `echo` has
/// not run in 30 days.
fn seed_inventory(conn: &Connection) {
    let families = [
        ("alpha", 2, 144_000.0, 10, 3),
        ("bravo", 1, 72_000.0, 0, 0),
        ("charlie", 1, 3_600.0, 2, 0),
        ("delta", 1, 360_000.0, 1, 0),
        ("echo", 1, 0.0, 0, 0),
    ];
    let mut seq = 0;
    for (family, checks, cpu_s, bugs, none) in families {
        for n in 0..checks {
            let name = format!("{family}:c{n}");
            conn.execute(
                "INSERT INTO checks (name, family, kind, state, check_group)
                 VALUES (?1, ?2, 'regression', 'on', 'g')",
                [&name, family],
            )
            .unwrap();
            if family != "echo" {
                conn.execute(
                    "INSERT INTO check_run_days VALUES ('2026-12-08', ?1, 'gate', 4, 0, 1.0)",
                    [&name],
                )
                .unwrap();
            }
        }
        if cpu_s > 0.0 {
            conn.execute(
                "INSERT INTO records (machine, verb, class, family, queued_s, wall_s, cpu_s,
                     peak_mb, ignite, at)
                 VALUES ('m', 'test', 'agent', ?1, 0, 1, ?2, 1, 'x', '2026-12-08T10:00:00.000Z')",
                rusqlite::params![family, cpu_s],
            )
            .unwrap();
        }
        for (outcome, count) in [("product", bugs), ("none", none)] {
            for _ in 0..count {
                seq += 1;
                conn.execute(
                    "INSERT INTO check_fix_outcomes (close_seq, check_name, ticket, at, outcome, source)
                     VALUES (?1, ?2, 'T', '2026-12-07T10:00:00.000Z', ?3, 'regression')",
                    rusqlite::params![seq, format!("{family}:c0"), outcome],
                )
                .unwrap();
            }
        }
    }
    conn.execute(
        "INSERT INTO flaky (check_name, hash, commit_sha, machine, at)
         VALUES ('alpha:c1', 'h', 'sha', 'm', '2026-12-08T10:00:00.000Z')",
        [],
    )
    .unwrap();
}

/// The family names of the table's rows, in order.
fn row_order(html: &str) -> Vec<String> {
    html.split("<tr><td><a href=\"checks/")
        .skip(1)
        .map(|row| row.split_once("?days").unwrap().0.to_owned())
        .collect()
}

#[test]
fn the_inventory_headline_counts_families_that_find_bugs_and_those_that_find_none() {
    let conn = hub::open_in_memory().unwrap();
    seed_inventory(&conn);
    let part = text(&conn, "/checks/part/inventory", &[("days", "7")]);
    assert!(
        part.contains(
            "2 families find 92% of bugs; 1 family spends 20 core-hours a week finding none"
        ),
        "{part}"
    );
    // Cost per bug: 40/10 is plain, 20 with no bugs is red, 0.5 is green, 100 is red.
    assert!(
        part.contains("<span class=\"c-tone-red\">none caught</span>"),
        "{part}"
    );
    assert!(
        part.contains("<span class=\"c-tone-green\">0.5</span>"),
        "{part}"
    );
    assert!(
        part.contains("<span class=\"c-tone-red\">100</span>"),
        "{part}"
    );
    assert!(part.contains("<td class=\"c-num\">4.0</td></tr>"), "{part}");
    // Only the family with checks and no runs carries the chip.
    assert_eq!(part.matches("no runs in 30 days").count(), 1, "{part}");
    assert!(
        part.contains("<td class=\"c-num\">3</td>"),
        "alpha's no-fix-needed count"
    );
    assert!(part.contains("href=\"?days=7&amp;sort=bugs#inventory\""));
}

#[test]
fn the_inventory_sorts_by_cost_by_default_and_by_the_column_named() {
    let conn = hub::open_in_memory().unwrap();
    seed_inventory(&conn);
    let by = |sort: &[(&str, &str)]| {
        let mut query = vec![("days", "7")];
        query.extend_from_slice(sort);
        row_order(&text(&conn, "/checks/part/inventory", &query))
    };
    assert_eq!(by(&[]), ["delta", "alpha", "bravo", "charlie", "echo"]);
    assert_eq!(
        by(&[("sort", "bugs")]),
        ["alpha", "charlie", "delta", "bravo", "echo"]
    );
    assert_eq!(
        by(&[("sort", "family")]),
        ["alpha", "bravo", "charlie", "delta", "echo"]
    );
    assert_eq!(by(&[("sort", "nonsense")]), by(&[]));
    // The page's fragment address carries the sort.
    let page = text(&conn, "/checks", &[("sort", "bugs")]);
    assert!(
        page.contains("data-include=\"/checks/part/inventory?days=7&amp;sort=bugs\""),
        "{page}"
    );
}

#[test]
fn the_value_scatter_has_one_point_per_family_with_its_cost_and_bugs() {
    let conn = hub::open_in_memory().unwrap();
    seed_inventory(&conn);
    let part = text(&conn, "/checks/part/value", &[("days", "7")]);
    assert!(
        part.contains("Cost against bugs caught, per family"),
        "{part}"
    );
    let chart = part.split("<details").next().unwrap();
    assert_eq!(
        titles(chart),
        [
            "alpha: 40 core-h / week, 10 bugs caught, 2 checks",
            "bravo: 20 core-h / week, 0 bugs caught, 1 checks",
            "charlie: 1.0 core-h / week, 2 bugs caught, 1 checks",
            "delta: 100 core-h / week, 1 bugs caught, 1 checks",
        ],
        "echo has no CPU and so no point"
    );
}

/// Seeds what the master card and the tiles read, with `master` held when `held` is set.
fn seed_now(conn: &Connection, held: bool) {
    let mut sql = String::from(
        "INSERT INTO tips (commit_sha, seen, verified, state) VALUES
           ('aaaaaaaaaaaa', '2026-12-08T10:00:00.000Z', '2026-12-08T10:30:00.000Z', 'verified');
         INSERT INTO checks (name, family, kind, check_group) VALUES ('rust::a', 'rust', 'regression', 'g');
         INSERT INTO records (machine, verb, class, queued_s, wall_s, cpu_s, peak_mb, ignite, at) VALUES
           ('m', 'test', 'build', 0, 1, 7200, 1, 'x', '2026-12-09T10:00:00.000Z'),
           ('m', 'test', 'build', 0, 1, 3600, 1, 'x', '2026-12-09T11:00:00.000Z');
         INSERT INTO compile_units (record, crate_name, mode, cpu_s, rebuilt) VALUES (1, 'k', 'debug', 3600, 1);
         INSERT INTO flaky (check_name, hash, commit_sha, machine, at) VALUES
           ('rust::a', 'h1', 'c1', 'm', '2026-12-09T09:00:00.000Z'),
           ('rust::a', 'h2', 'c1', 'm', '2026-12-09T09:10:00.000Z'),
           ('rust::b', 'h3', 'c1', 'm', '2026-12-09T09:20:00.000Z');
         INSERT INTO check_fix_outcomes (close_seq, check_name, ticket, at, outcome, source) VALUES
           (1, 'rust::a', 'T1', '2026-12-01T00:00:00.000Z', 'product', 'regression'),
           (2, 'rust::b', 'T2', '2026-12-02T00:00:00.000Z', 'product', 'regression'),
           (3, 'rust::c', 'T3', '2026-12-03T00:00:00.000Z', 'none', 'regression');",
    );
    if held {
        sql.push_str(
            "INSERT INTO tips (commit_sha, seen, verified, state) VALUES
               ('bbbbbbbbbbbb', '2026-12-09T14:44:00.000Z', NULL, 'failed'),
               ('dddddddddddd', '2026-12-09T14:50:00.000Z', NULL, 'superseded'),
               ('cccccccccccc', '2026-12-09T14:54:00.000Z', NULL, 'verifying');
             INSERT INTO regressions (check_name, ticket, first_bad, last_good, state) VALUES
               ('rust::a', 'T9', 'bbbbbbbbbbbb', 'aaaaaaaaaaaa', 'open'),
               ('rust::b', 'T8', 'zzzzzzzzzzzz', 'aaaaaaaaaaaa', 'open');
             INSERT INTO tip_claims (commit_sha, family, batch, machine, expires_at) VALUES
               ('cccccccccccc', 'rust', 1, 'm', '2026-12-09T15:34:00.000Z'),
               ('bbbbbbbbbbbb', 'old', 1, 'm', '2026-12-09T15:34:00.000Z');",
        );
    }
    conn.execute_batch(&sql).unwrap();
}

#[test]
fn a_held_master_shows_its_hold_blockers_rounds_and_tiles() {
    let conn = hub::open_in_memory().unwrap();
    seed_now(&conn, true);
    let part = text(&conn, "/checks/part/now", &[("days", "7")]);
    assert!(part.contains("master has been held for 40 min"), "{part}");
    assert!(part.contains("master held"), "{part}");
    assert!(
        part.contains("staging is 3 commits ahead of master. Tip ccccccccc is verifying."),
        "{part}"
    );
    // The regression at a blocking tip and the live claim at the newest tip, not the others.
    assert!(part.contains("rust::a") && part.contains("T9"), "{part}");
    assert!(!part.contains("rust::b</"), "{part}");
    assert!(part.contains("lapses in 10 min"), "{part}");
    assert!(!part.contains(">old<"), "{part}");
    assert!(
        part.contains("Only 50% of rounds that finished passed (1 of 2)"),
        "{part}"
    );
    for tile in [
        ">Core-hours</div><div class=\"c-checks-tile-figure\">3.0</div>",
        ">Compiling</div><div class=\"c-checks-tile-figure\">33%</div>",
        ">Tip rounds passing</div><div class=\"c-checks-tile-figure\">50%</div>",
        ">Flaky results</div><div class=\"c-checks-tile-figure\">3</div><div class=\"c-checks-tile-detail\">in 2 checks</div>",
        ">Open regressions</div><div class=\"c-checks-tile-figure\">2</div><div class=\"c-checks-tile-detail\">2 bugs caught to date</div>",
    ] {
        assert!(part.contains(tile), "{tile}\n{part}");
    }
}

#[test]
fn a_current_master_says_so_and_has_no_blockers() {
    let conn = hub::open_in_memory().unwrap();
    seed_now(&conn, false);
    let part = text(&conn, "/checks/part/now", &[("days", "7")]);
    assert!(part.contains("master is current"), "{part}");
    assert!(part.contains("staging is 0 commits ahead"), "{part}");
    assert!(part.contains("Nothing holds master."), "{part}");
    assert!(
        part.contains("100% of rounds that finished passed"),
        "{part}"
    );
    assert!(!part.contains("Only "), "{part}");
}

/// A record `days_ago` days before `NOW`, and its ID.
fn seed_record(
    conn: &Connection,
    verb: &str,
    class: &str,
    family: Option<&str>,
    cpu_s: f64,
    days_ago: f64,
) -> i64 {
    let at = Timestamp::parse(NOW)
        .unwrap()
        .plus_seconds(-days_ago * 86_400.0)
        .to_string();
    conn.execute(
        "INSERT INTO records (machine, verb, class, family, queued_s, wall_s, cpu_s, peak_mb, ignite, at)
         VALUES ('m-1', ?1, ?2, ?3, 0, 10, ?4, 100, 'abc', ?5)",
        rusqlite::params![verb, class, family, cpu_s, at],
    )
    .unwrap();
    conn.last_insert_rowid()
}

fn seed_unit(conn: &Connection, record: i64, name: &str, mode: &str, cpu_s: f64, rebuilt: i64) {
    conn.execute(
        "INSERT INTO compile_units (record, crate_name, mode, cpu_s, rebuilt) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![record, name, mode, cpu_s, rebuilt],
    )
    .unwrap();
}

#[test]
fn the_time_section_says_when_nothing_is_recorded() {
    let conn = hub::open_in_memory().unwrap();
    let part = text(&conn, "/checks/part/time", &[]);
    assert!(
        part.contains("c-empty") && !part.contains("c-checks-headline"),
        "{part}"
    );
}

#[test]
fn the_time_section_names_compiling_when_it_costs_more_than_running() {
    let conn = hub::open_in_memory().unwrap();
    let build = seed_record(&conn, "build", "agent", None, 7200.0, 1.0);
    seed_unit(&conn, build, "alpha", "build", 3600.0, 1);
    seed_unit(&conn, build, "alpha", "test", 1800.0, 1);
    let build = seed_record(&conn, "build", "land", None, 3600.0, 2.0);
    seed_unit(&conn, build, "alpha", "build", 1800.0, 0);
    seed_record(&conn, "test", "agent", Some("oracle"), 3600.0, 1.0);
    seed_record(&conn, "tip", "tip", Some("oracle"), 3600.0, 1.0);
    seed_record(&conn, "land", "land", Some("script"), 1800.0, 3.0);
    seed_record(&conn, "wait", "idle", None, 1800.0, 1.0);
    // Outside the window, so uncounted.
    seed_record(&conn, "test", "agent", Some("oracle"), 36_000.0, 20.0);
    let part = text(&conn, "/checks/part/time", &[("days", "7")]);
    assert!(
        part.contains("Compiling uses more CPU than running every check combined"),
        "{part}"
    );
    // 3 h compiling, 2.5 h running, 0.5 h other: 6 core-hours.
    assert!(
        part.contains(
            "6.0 core-hours in the last 7 days: 3.0 compiling, 2.5 running checks, 0.5 other."
        ),
        "{part}"
    );
    assert!(part.contains("<tr><td>Your own commands</td><td class=\"c-num\">2.0</td><td class=\"c-num\">1.0</td><td class=\"c-num\">–</td>") || part.contains("<td>Your own commands</td><td class=\"c-num\">2.0</td><td class=\"c-num\">1.0</td><td class=\"c-num\">0</td>"), "{part}");
    assert!(part.contains("<tr><td>alpha</td><td class=\"c-num\">1.5</td><td class=\"c-num\">1</td><td class=\"c-num\">2</td></tr>"), "{part}");
    assert!(
        part.contains("<td>alpha (test)</td><td class=\"c-num\">0.5</td>"),
        "{part}"
    );
    assert!(part.contains("<tr><td>oracle</td><td class=\"c-num\">1.0</td><td class=\"c-num\">0</td><td class=\"c-num\">1.0</td><td class=\"c-num\">2.0</td></tr>"), "{part}");
    assert!(part.contains("<td>script</td>"), "{part}");
}

#[test]
fn the_time_section_gives_the_shares_when_running_costs_more() {
    let conn = hub::open_in_memory().unwrap();
    seed_record(&conn, "build", "agent", None, 3600.0, 1.0);
    seed_record(&conn, "check", "agent", Some("oracle"), 10_800.0, 1.0);
    let part = text(&conn, "/checks/part/time", &[("days", "1")]);
    assert!(
        part.contains("Running checks uses 75% of CPU; compiling uses 25%"),
        "{part}"
    );
    assert!(part.contains("No compile times are recorded"), "{part}");
}

fn tip_round(commit: &str, at: &str, wall_s: f64, spans: Vec<FamilySpan>) -> TipRound {
    TipRound {
        commit: Commit::new(commit).unwrap(),
        machine: MachineId::new("jarvis").unwrap(),
        at: Timestamp::parse(at).unwrap(),
        wall_s,
        sleep_s: None,
        ran: 10,
        cached: 0,
        checks_s: 1200.0,
        listing_s: 120.0,
        listing_alone_s: None,
        building_s: 600.0,
        waiting_s: 60.0,
        budget: None,
        decisions: Vec::new(),
        spans,
    }
}

fn span(family: &str, phase: SpanPhase, start_s: f64, end_s: f64) -> FamilySpan {
    FamilySpan {
        family: family.to_owned(),
        phase,
        start_s,
        end_s,
    }
}

#[test]
fn the_tip_round_section_gives_phase_means_and_the_newest_round_with_spans() {
    let conn = hub::open_in_memory().unwrap();
    let part = text(&conn, "/checks/part/tip-round", &[]);
    assert!(part.contains("No tip round is recorded"), "{part}");

    // Two rounds in the window, neither with spans: the means, and the timeline's empty state.
    hub::tip_rounds::record(
        &conn,
        &tip_round("1111111111", "2026-12-08T10:00:00.000Z", 600.0, Vec::new()),
    )
    .unwrap();
    hub::tip_rounds::record(
        &conn,
        &tip_round("2222222222", "2026-12-08T11:00:00.000Z", 1200.0, Vec::new()),
    )
    .unwrap();
    let part = text(&conn, "/checks/part/tip-round", &[]);
    assert!(
        part.contains("A tip round takes 15 minutes, and families spend most of it running checks"),
        "{part}"
    );
    assert!(part.contains("2 rounds in the last 7 days"), "{part}");
    assert!(part.contains("Families run at once"), "{part}");
    assert!(
        part.contains("No round has recorded per-family times yet."),
        "{part}"
    );

    // A round with spans: its lanes, the marker where master moves, and the older round's link.
    let spans = vec![
        span("alpha", SpanPhase::Building, 0.0, 120.0),
        span("alpha", SpanPhase::ChecksBefore, 120.0, 300.0),
        span("beta", SpanPhase::ChecksBefore, 30.0, 420.0),
        span("beta", SpanPhase::ChecksAfter, 420.0, 540.0),
    ];
    hub::tip_rounds::record(
        &conn,
        &tip_round("3333333333", "2026-12-09T09:00:00.000Z", 600.0, spans),
    )
    .unwrap();
    let part = text(&conn, "/checks/part/tip-round", &[]);
    assert!(part.contains("master moves · 7.0 min"), "{part}");
    assert!(part.contains("333333333"), "the round's commit");
    assert!(part.contains("jarvis"));
    assert!(!part.contains("No round has recorded"), "{part}");
    let titles = titles(&part);
    assert!(
        titles
            .iter()
            .any(|t| t == "beta · Running checks after master moved · 7.0–9.0 min"),
        "{titles:?}"
    );
    assert!(
        titles.iter().any(|t| t == "alpha · Building · 0–2.0 min"),
        "{titles:?}"
    );
    // Families are ordered by the end of their last span: alpha (5 min) before beta (9 min).
    assert!(part.find("alpha").unwrap() < part.find("beta").unwrap());
    assert!(
        !part.contains("round=") && part.contains("<span class=\"c-muted\">Next round"),
        "the newest round has no next round to link: {part}"
    );
    assert!(part.contains("Previous round"), "{part}");

    // `?round=` shows a named round; one without spans shows the empty state.
    let missing = text(&conn, "/checks/part/tip-round", &[("round", "1")]);
    assert!(
        missing.contains("No round has recorded per-family times yet."),
        "{missing}"
    );
}

fn seed_flaky(conn: &Connection, checks: &[(&str, &str, &str)], reports: &[(&str, &str, u32)]) {
    for (name, family, state) in checks {
        conn.execute(
            "INSERT INTO checks (name, family, kind, state, check_group)
             VALUES (?1, ?2, 'regression', ?3, 'g')",
            [name, family, state],
        )
        .unwrap();
    }
    for (name, day, count) in reports {
        for n in 0..*count {
            conn.execute(
                "INSERT INTO flaky (check_name, hash, commit_sha, machine, at)
                 VALUES (?1, ?2, 'c', 'm', ?3)",
                rusqlite::params![name, format!("{day}-{n}"), format!("{day}T10:00:00.000Z")],
            )
            .unwrap();
        }
    }
}

#[test]
fn the_flaky_section_names_a_family_with_most_flaky_checks_and_counts_dots_per_day() {
    let conn = hub::open_in_memory().unwrap();
    seed_flaky(
        &conn,
        &[
            ("alpha::unit::a", "alpha", "off"),
            ("alpha::unit::b", "alpha", "on"),
            ("alpha::unit::c", "alpha", "on"),
            ("beta::x", "beta", "on"),
        ],
        &[
            ("alpha::unit::a", "2026-12-08", 2),
            ("alpha::unit::a", "2026-12-09", 1),
            ("alpha::unit::b", "2026-12-09", 1),
            ("alpha::unit::c", "2026-12-07", 1),
            ("beta::x", "2026-12-09", 1),
            // Before the seven-day window, so not counted.
            ("beta::x", "2026-11-01", 5),
        ],
    );
    let page = text(&conn, "/checks/part/flaky", &[]);
    assert!(
        page.contains("alpha has 3 flaky checks, more than every other family together"),
        "{page}"
    );
    let dots = titles(&page);
    assert!(dots.contains(&"2026-12-08: 2".to_owned()), "{dots:?}");
    assert!(dots.contains(&"2026-12-09: 1".to_owned()), "{dots:?}");
    assert!(!dots.iter().any(|t| t.contains("2026-11-01")), "{dots:?}");
    // The "off" chip is on the switched-off check only, and its name drops the family prefix.
    assert_eq!(page.matches(">off</span>").count(), 1, "{page}");
    assert!(page.contains(">unit::a</span>"), "{page}");
    assert!(
        page.contains("<td class=\"c-num\">3</td><td>off</td>"),
        "{page}"
    );
}

#[test]
fn the_flaky_section_counts_checks_when_no_family_dominates() {
    let conn = hub::open_in_memory().unwrap();
    seed_flaky(
        &conn,
        &[("alpha::a", "alpha", "on"), ("beta::b", "beta", "on")],
        &[("alpha::a", "2026-12-09", 1), ("beta::b", "2026-12-09", 1)],
    );
    conn.execute(
        "UPDATE flaky SET filed = 'T1' WHERE check_name = 'alpha::a'",
        [],
    )
    .unwrap();
    let page = text(&conn, "/checks/part/flaky", &[("days", "30")]);
    assert!(
        page.contains("2 checks gave flaky results in the last 30 days"),
        "{page}"
    );
    assert!(
        page.contains("href=\"/T1\""),
        "the name links to its ticket: {page}"
    );
}

fn seed_costs(conn: &Connection, rows: &[(&str, &str, f64, &str)]) {
    for (name, family, median, costs) in rows {
        conn.execute(
            "INSERT INTO checks (name, family, kind, state, check_group)
             VALUES (?1, ?2, 'regression', 'on', 'g')",
            [name, family],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO check_costs (check_name, costs, median, unit) VALUES (?1, ?2, ?3, 'instructions')",
            rusqlite::params![name, costs, median],
        )
        .unwrap();
    }
}

fn slow_with_budget(conn: &Connection, budget: Option<f64>) -> String {
    let request = Request {
        method: "GET".to_owned(),
        path: "/checks/part/slow".to_owned(),
        query: Vec::new(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let site = ignite_hub::dashboard::serve::Site {
        project: "proj",
        tip_billions: budget,
        ..Default::default()
    };
    let response = ignite_hub::dashboard::serve::serve_with(
        conn,
        &request,
        &site,
        Timestamp::parse(NOW).unwrap(),
    )
    .unwrap();
    String::from_utf8(response.body).unwrap()
}

#[test]
fn the_slow_section_counts_whole_tip_rounds_or_names_the_slowest_cost() {
    let conn = hub::open_in_memory().unwrap();
    assert!(slow_with_budget(&conn, Some(100.0)).contains("No check costs are recorded yet."),);
    seed_costs(
        &conn,
        &[
            ("alpha::big", "alpha", 450.0, "[400.0, 450.0, 500.0]"),
            ("beta::small", "beta", 20.0, "[20.0]"),
        ],
    );
    let page = slow_with_budget(&conn, Some(100.0));
    assert!(
        page.contains("One alpha check costs more than 4 whole tip rounds"),
        "{page}"
    );
    assert!(
        page.contains("<th class=\"c-num\">× tip budget</th>"),
        "{page}"
    );
    assert!(
        page.contains("<td class=\"c-num\">450</td><td class=\"c-num\">4.5</td>"),
        "{page}"
    );
    assert!(page.contains("c-chart-spark"), "{page}");

    // A budget the top check does not twice exceed, and a hub with none.
    let page = slow_with_budget(&conn, Some(300.0));
    assert!(
        page.contains("The slowest check costs 450 billion instructions"),
        "{page}"
    );
    let page = slow_with_budget(&conn, None);
    assert!(
        page.contains("The slowest check costs 450 billion instructions"),
        "{page}"
    );
    assert!(
        !page.contains("tip budget"),
        "the column is left out: {page}"
    );
}
