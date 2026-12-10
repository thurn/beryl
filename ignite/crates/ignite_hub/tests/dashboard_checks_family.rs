//! A check family's page at `/checks/<family>` against a seeded hub database.

use rusqlite::Connection;

use ignite_core::time::Timestamp;
use ignite_hub::dashboard::serve::serve;
use ignite_hub::routes::Request;
use ignite_store::hub;

const NOW: &str = "2026-12-09T15:24:00.000Z";

fn text(conn: &Connection, path: &str) -> String {
    let request = Request {
        method: "GET".to_owned(),
        path: path.to_owned(),
        query: Vec::new(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let response = serve(conn, &request, "proj", Timestamp::parse(NOW).unwrap()).expect("a route");
    assert_eq!(response.status, 200, "{path}");
    String::from_utf8(response.body).unwrap()
}

/// Seeds `count` checks in family `fam`, check `n` having run `n + 1` times at the gate.
fn seed_family(conn: &Connection, fam: &str, count: usize) {
    for n in 0..count {
        let name = format!("{fam}:c{n:03}");
        conn.execute(
            "INSERT INTO checks (name, family, kind, state, check_group)
             VALUES (?1, ?2, 'regression', 'on', 'g')",
            [&name, fam],
        )
        .unwrap();
        // Later checks cost more, so the costliest come first.
        conn.execute(
            "INSERT INTO check_run_days VALUES ('2026-12-08', ?1, 'gate', 4, 0, ?2)",
            rusqlite::params![name, (n + 1) as f64 * 3600.0],
        )
        .unwrap();
    }
}

#[test]
fn a_family_page_has_a_row_for_each_of_its_checks() {
    let conn = hub::open_in_memory().unwrap();
    seed_family(&conn, "fam", 3);
    conn.execute(
        "INSERT INTO flaky (check_name, hash, commit_sha, machine, at)
         VALUES ('fam:c000', 'h', 'sha', 'm', '2026-12-08T10:00:00.000Z')",
        [],
    )
    .unwrap();
    for (seq, outcome) in [(1, "product"), (2, "product"), (3, "none")] {
        conn.execute(
            "INSERT INTO check_fix_outcomes (close_seq, check_name, ticket, at, outcome, source)
             VALUES (?1, 'fam:c001', 'T', '2026-12-07T10:00:00.000Z', ?2, 'regression')",
            rusqlite::params![seq, outcome],
        )
        .unwrap();
    }
    let page = text(&conn, "/checks/fam");
    assert!(page.contains("3 checks in this family"), "{page}");
    assert!(!page.contains("more</p>"), "{page}");
    let rows: Vec<&str> = page.split("<tr><td>").skip(1).collect();
    assert_eq!(rows.len(), 3, "{page}");
    // Costliest first: 3, 2 and 1 core-hours over the week's 1 week.
    assert!(rows[0].starts_with("fam:c002</td>"), "{page}");
    assert!(rows[2].starts_with("fam:c000</td>"), "{page}");
    assert!(rows[0].contains("</i></span>3.0</td>"), "{}", rows[0]);
    // c001: 2 core-hours, 2 bugs, 1 with no fix needed, 1 core-hour per bug.
    assert!(rows[1].contains("2.0"), "{}", rows[1]);
    assert!(rows[1].contains("c-tone-green\">1.0</span>"), "{}", rows[1]);
    // c000 has the one flaky report.
    assert!(
        rows[2].contains("<td class=\"c-num\">1</td>"),
        "{}",
        rows[2]
    );
}

#[test]
fn a_family_page_lists_the_200_costliest_checks_and_counts_the_rest() {
    let conn = hub::open_in_memory().unwrap();
    seed_family(&conn, "big", 205);
    let page = text(&conn, "/checks/big");
    assert_eq!(page.matches("<tr><td>big:c").count(), 200, "listed");
    assert!(page.contains("and 5 more"), "{page}");
    assert!(page.contains("big:c204"), "the costliest is listed");
    assert!(!page.contains("big:c004"), "the cheapest is not");
}

/// A fix outcome: close sequence, check, ticket, time, outcome, first bad commit (none for a
/// flaky check) and fixing commit.
type Outcome<'a> = (
    i64,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    Option<&'a str>,
    &'a str,
);

/// Product outcomes in family `fam`: one landing that fixed three checks one commit broke, a
/// later fix of a flaky check, a test-only fix, and a catch older than the week's window.
fn seed_catches(conn: &Connection) {
    let rows: [Outcome; 6] = [
        (
            1,
            "fam:c000",
            "TA",
            "2026-12-08T09:00:00.000Z",
            "product",
            Some("bad1aaaaaaaaaaaa"),
            "fix1bbbbbbbbbbbb",
        ),
        (
            1,
            "fam:c001",
            "TA",
            "2026-12-08T09:00:00.000Z",
            "product",
            Some("bad1aaaaaaaaaaaa"),
            "fix1bbbbbbbbbbbb",
        ),
        (
            1,
            "fam:c002",
            "TA",
            "2026-12-08T09:00:00.000Z",
            "product",
            Some("bad1aaaaaaaaaaaa"),
            "fix1bbbbbbbbbbbb",
        ),
        (
            2,
            "fam:c003",
            "TB",
            "2026-12-09T09:00:00.000Z",
            "product",
            None,
            "fix2cccccccccccc",
        ),
        (
            3,
            "fam:c003",
            "TC",
            "2026-12-09T10:00:00.000Z",
            "test-only",
            Some("bad2"),
            "fix3dddddddddddd",
        ),
        (
            4,
            "fam:c003",
            "TD",
            "2026-11-01T10:00:00.000Z",
            "product",
            Some("bad3"),
            "fix4eeeeeeeeeeee",
        ),
    ];
    for (seq, check, ticket, at, outcome, first_bad, fix) in rows {
        conn.execute(
            "INSERT INTO check_fix_outcomes
                 (close_seq, check_name, ticket, at, outcome, source, first_bad, fixing_commit)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                seq,
                check,
                ticket,
                at,
                outcome,
                if first_bad.is_some() {
                    "regression"
                } else {
                    "flaky"
                },
                first_bad,
                fix
            ],
        )
        .unwrap();
    }
}

/// The page at `path`, served by a hub that links commits to a GitHub repository.
fn with_github(conn: &Connection, path: &str) -> String {
    use ignite_hub::dashboard::serve::{Site, serve_with};
    let request = Request {
        method: "GET".to_owned(),
        path: path.to_owned(),
        query: Vec::new(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let site = Site {
        project: "proj",
        github_repository: Some("https://github.com/o/r"),
        ..Site::default()
    };
    let response = serve_with(conn, &request, &site, Timestamp::parse(NOW).unwrap()).unwrap();
    assert_eq!(response.status, 200, "{path}");
    String::from_utf8(response.body).unwrap()
}

#[test]
fn a_bugs_caught_count_opens_the_fixes_behind_it() {
    let conn = hub::open_in_memory().unwrap();
    seed_family(&conn, "fam", 4);
    seed_catches(&conn);
    let page = with_github(&conn, "/checks/fam");
    let rows: Vec<&str> = page.split("<tr><td>").skip(1).collect();
    assert_eq!(rows.len(), 4, "{page}");
    // c000 has one catch: its count opens a list with the fix, the breaking commit and the
    // ticket.
    let c000 = rows
        .iter()
        .find(|row| row.starts_with("fam:c000<"))
        .unwrap();
    assert!(c000.contains("popovertarget=\"catches-"), "{c000}");
    assert!(
        c000.contains("1 bug caught by fam:c000, in 1 fix"),
        "{c000}"
    );
    assert!(
        c000.contains("https://github.com/o/r/commit/fix1bbbbbbbbbbbb"),
        "{c000}"
    );
    assert!(
        c000.contains("https://github.com/o/r/commit/bad1aaaaaaaaaaaa"),
        "{c000}"
    );
    assert!(c000.contains("href=\"/TA\""), "{c000}");
    // c003's flaky fix is listed, but not its test-only fix or its catch before the window.
    let c003 = rows
        .iter()
        .find(|row| row.starts_with("fam:c003<"))
        .unwrap();
    assert!(
        c003.contains("fix2cccccccccccc") && c003.contains(">flaky<"),
        "{c003}"
    );
    assert!(
        !page.contains("fix3dddd") && !page.contains("fix4eeee"),
        "{page}"
    );
    // Every popover on the page has its own element.
    let mut ids: Vec<&str> = page
        .split("popover id=\"")
        .skip(1)
        .map(|rest| &rest[..rest.find('"').unwrap()])
        .collect();
    let listed = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!((listed, ids.len()), (4, 4), "{page}");
}

#[test]
fn a_family_count_on_the_checks_page_groups_its_bugs_by_fix() {
    let conn = hub::open_in_memory().unwrap();
    seed_family(&conn, "fam", 4);
    seed_catches(&conn);
    let part = with_github(&conn, "/checks/part/inventory");
    // Four bugs, from two landings; the one that fixed three checks names the first of them.
    assert!(part.contains("4 bugs caught by fam, in 2 fixes"), "{part}");
    assert!(
        part.contains("fam:c000 <span class=\"c-muted\">and 2 more</span>"),
        "{part}"
    );
}

#[test]
fn a_count_without_catches_is_plain_text() {
    let conn = hub::open_in_memory().unwrap();
    seed_family(&conn, "fam", 1);
    let page = text(&conn, "/checks/fam");
    assert!(!page.contains("popover"), "{page}");
}
