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
