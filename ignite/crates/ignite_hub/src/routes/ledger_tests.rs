//! The ledger against seeded hub databases: what each part prints, and that no query reads the
//! hub's large tables.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::time::Timestamp;
use ignite_store::hub::{self, ticket_spend};

use super::{QUERIES, handle};
use crate::routes::Request;

const NOW: &str = "2026-11-17T12:00:00.000Z";

fn now() -> Timestamp {
    Timestamp::parse(NOW).unwrap()
}

/// Adds a ticket. `fields` names further columns and their SQL values, such as
/// `("labels", "'[\"flaky\"]'")`.
fn ticket(conn: &Connection, id: &str, kind: &str, status: &str, fields: &[(&str, &str)]) {
    let parent = id
        .rsplit_once('.')
        .map_or("NULL".to_owned(), |(parent, _)| format!("'{parent}'"));
    let (title, kind, status) = (
        format!("'Title of {id}'"),
        format!("'{kind}'"),
        format!("'{status}'"),
    );
    let id = format!("'{id}'");
    let mut row: Vec<(&str, &str)> = vec![
        ("id", &id),
        ("parent", &parent),
        ("title", &title),
        ("type", &kind),
        ("status", &status),
        ("created_at", "'2026-11-17T08:00:00Z'"),
        ("updated_at", "'2026-11-17T08:00:00Z'"),
        ("created_by", "'seed'"),
        ("version", "1"),
    ];
    for (column, value) in fields {
        row.retain(|(c, _)| c != column);
        row.push((column, value));
    }
    let columns: Vec<&str> = row.iter().map(|(c, _)| *c).collect();
    let values: Vec<&str> = row.iter().map(|(_, v)| *v).collect();
    conn.execute(
        &format!(
            "INSERT INTO tickets ({}) VALUES ({})",
            columns.join(", "),
            values.join(", ")
        ),
        [],
    )
    .unwrap();
}

/// Adds a legacy spend window with no time segments.
fn spend(conn: &Connection, ticket: &str, start: &str, hours: f64, dollars: f64) {
    spend_with_time(conn, ticket, start, hours, dollars, &json!([]));
}

fn spend_with_time(
    conn: &Connection,
    ticket: &str,
    start: &str,
    hours: f64,
    dollars: f64,
    time: &Value,
) {
    let start = Timestamp::parse(start).unwrap();
    let end = Timestamp::from_millis(start.millis() + (hours * 3_600_000.0) as i64);
    let window = json!({
        "ticket": ticket, "window": format!("claude:{ticket}:{start}"), "provider": "claude",
        "session": format!("local_{ticket}"), "start": start.to_string(), "end": end.to_string(),
        "time": time, "dollars": [{"c": "model", "g": "model", "d": dollars / 2.0},
                                 {"c": "model", "g": "model", "d": dollars / 2.0}],
    });
    assert!(ticket_spend::record(conn, "m-one", &window, now()).unwrap());
}

fn ledger(conn: &mut Connection, query: &str) -> Value {
    let request = Request {
        method: "GET".to_owned(),
        path: "/ledger".to_owned(),
        query: query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let response = handle(conn, &request, now()).expect("the ledger answers /ledger");
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

/// The lines of the part named `name`.
fn lines(reply: &Value, name: &str) -> Vec<String> {
    serde_json::from_value(part(reply, name)["lines"].clone()).unwrap()
}

fn part<'a>(reply: &'a Value, name: &str) -> &'a Value {
    reply["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["name"] == name)
        .unwrap_or_else(|| panic!("no part {name} in {reply}"))
}

/// One ticket of each class, each with spend in the period, and a closed or landed ticket of
/// most of them.
fn every_class() -> Connection {
    let conn = hub::open_in_memory().unwrap();
    let closed = [("closed_at", "'2026-11-17T09:00:00Z'")];
    let landed = [
        ("closed_at", "'2026-11-17T09:00:00Z'"),
        ("landed_at", "'2026-11-17T09:00:00Z'"),
    ];
    ticket(&conn, "TMETA", "meta", "open", &[]);
    ticket(&conn, "TMETA.1", "task", "closed", &closed);
    ticket(&conn, "TEPIC", "epic", "open", &[]);
    ticket(&conn, "TEPIC.1", "task", "closed", &landed);
    ticket(
        &conn,
        "TFAULT",
        "task",
        "closed",
        &[closed[0], ("labels", "'[\"justiciar\"]'")],
    );
    ticket(
        &conn,
        "TREPAIR",
        "bug",
        "closed",
        &[landed[0], landed[1], ("labels", "'[\"flaky\"]'")],
    );
    ticket(&conn, "TSUST", "task", "open", &[]);
    spend(&conn, "TEPIC.1", "2026-11-17T09:00:00Z", 2.0, 10.5);
    spend(&conn, "TSUST", "2026-11-17T09:00:00Z", 1.0, 3.0);
    spend(&conn, "TREPAIR", "2026-11-17T09:00:00Z", 0.5, 7.0);
    spend(&conn, "TFAULT", "2026-11-17T09:00:00Z", 0.25, 1.0);
    spend(&conn, "TMETA.1", "2026-11-17T09:00:00Z", 1.0, 2.0);
    // A window that started before the period is not counted.
    spend(&conn, "TSUST", "2026-11-15T09:00:00Z", 1.0, 100.0);
    conn
}

#[test]
fn mix_adds_up_hours_dollars_and_outcomes_by_class() {
    let reply = ledger(&mut every_class(), "");
    assert_eq!(reply["hours"], 24.0);
    let names: Vec<&str> = reply["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["mix", "standalone", "filers", "costly", "quality"]);
    // The lines the vizier's script printed for the same tickets.
    assert_eq!(
        lines(&reply, "mix"),
        [
            "epic work       2.0 h  $      10     1 landed     0 closed with nothing landed",
            "sustaining      1.0 h  $       3     0 landed     0 closed with nothing landed",
            "repair          0.5 h  $       7     1 landed     0 closed with nothing landed",
            "fault           0.2 h  $       1     0 landed     1 closed with nothing landed",
            "round           1.0 h  $       2     0 landed     1 closed with nothing landed",
        ]
    );
    assert_eq!(
        lines(&reply, "quality"),
        [
            "2 landings, 1 repair tickets that landed a fix or are still open (50.0 per 100 landings), \
          0 reverts, $7 on repairs ($7 each)"
        ]
    );
    // The old window falls out of a 24-hour period but not out of a week.
    let week = ledger(&mut every_class(), "hours=168");
    assert_eq!(week["hours"], 168.0);
    assert!(lines(&week, "mix")[1].starts_with("sustaining      2.0 h  $     103"));
}

#[test]
fn mix_and_costly_count_working_segments_and_all_posted_dollars() {
    let mut conn = hub::open_in_memory().unwrap();
    for id in ["TWORK", "TWAIT", "TLEGACY"] {
        ticket(&conn, id, "task", "open", &[]);
    }
    let start = "2026-11-17T09:00:00Z";
    spend_with_time(
        &conn,
        "TWORK",
        start,
        3.0,
        5.5,
        &json!([
            {"g": "queued", "s": 900, "t": 0},
            {"g": "model", "s": 1800, "t": 900},
            {"g": "checks", "s": 1800, "t": 2700},
            {"g": "background", "s": 900, "t": 4500},
            {"g": "person", "s": 3600, "t": 5400},
            {"g": "idle", "s": 1800, "t": 9000},
        ]),
    );
    spend_with_time(
        &conn,
        "TWAIT",
        start,
        1.0,
        4.25,
        &json!([{"g": "person", "s": 1800}, {"g": "idle", "s": 1800}]),
    );
    spend_with_time(
        &conn,
        "TLEGACY",
        start,
        2.0,
        3.0,
        &json!([{"g": "model"}, {"s": 3600}, {"g": "checks", "s": -100}]),
    );
    // This window overlaps the period but started before it.
    spend_with_time(
        &conn,
        "TWORK",
        "2026-11-16T11:00:00Z",
        2.0,
        100.0,
        &json!([{"g": "model", "s": 7200}]),
    );

    let reply = ledger(&mut conn, "");
    let sustaining = &part(&reply, "mix")["data"][1];
    assert_eq!(sustaining["class"], "sustaining");
    assert!((sustaining["hours"].as_f64().unwrap() - 3.5).abs() < 1e-6);
    assert_eq!(sustaining["dollars"], 12.75);
    let costly = &part(&reply, "costly")["data"];
    assert_eq!(costly[0]["ticket"], "TWORK");
    assert_eq!(costly[0]["hours"], 1.5);
    assert_eq!(costly[0]["dollars"], 5.5);
    assert_eq!(costly[1]["ticket"], "TWAIT");
    assert_eq!(costly[1]["hours"], 0.0);
    assert_eq!(costly[1]["dollars"], 4.25);
    assert_eq!(costly[2]["ticket"], "TLEGACY");
    assert!((costly[2]["hours"].as_f64().unwrap() - 2.0).abs() < 1e-6);
    assert_eq!(costly[2]["dollars"], 3.0);
}

#[test]
fn costly_lists_the_dearest_tickets_with_their_releases() {
    let mut conn = every_class();
    conn.execute_batch(
        "INSERT INTO ticket_releases (ticket, n, session, cause, note, at) VALUES
         ('TEPIC.1', 1, 'a', 'gave up', '', '2026-11-17T09:00:00Z'),
         ('TEPIC.1', 2, 'b', 'gave up', '', '2026-11-17T10:00:00Z');",
    )
    .unwrap();
    let costly = lines(&ledger(&mut conn, ""), "costly");
    assert_eq!(costly.len(), 5);
    assert_eq!(
        costly[0],
        "TEPIC.1      $    10   2.0 h  2 releases  epic work  Title of TEPIC.1"
    );
    assert!(costly[1].starts_with("TREPAIR      $     7   0.5 h  0 releases  repair"));
}

#[test]
fn standalone_tickets_show_whether_they_are_ready_blocked_or_need_a_person() {
    let mut conn = hub::open_in_memory().unwrap();
    let older = ("created_at", "'2026-11-16T06:00:00Z'");
    ticket(
        &conn,
        "TREADY",
        "task",
        "open",
        &[older, ("labels", "'[\"machine:jarvis\"]'")],
    );
    ticket(&conn, "TBLOCKED", "task", "open", &[]);
    ticket(
        &conn,
        "TBLOCKER",
        "task",
        "in_progress",
        &[("assignee", "'local_busy'")],
    );
    ticket(
        &conn,
        "TPERSON",
        "task",
        "open",
        &[("labels", "'[\"needs:person\"]'"), ("allocation", "0")],
    );
    ticket(&conn, "TWAITS", "task", "pending_approval", &[]);
    // Not standalone: held, under an epic, an epic, or closed.
    ticket(&conn, "THELD", "task", "open", &[("assignee", "'local_x'")]);
    ticket(&conn, "TEPIC", "epic", "open", &[]);
    ticket(&conn, "TEPIC.1", "task", "open", &[]);
    ticket(&conn, "TDONE", "task", "closed", &[]);
    conn.execute_batch(
        "INSERT INTO edges (src, dst, kind) VALUES ('TBLOCKED', 'TBLOCKER', 'blocks');",
    )
    .unwrap();
    let standalone = lines(&ledger(&mut conn, ""), "standalone");
    assert_eq!(standalone.len(), 4, "{standalone:?}");
    assert_eq!(
        standalone[0],
        "TREADY     30.0 h  ready              alloc  100  machine:jarvis   Title of TREADY"
    );
    let state = |id: &str| {
        let line = standalone.iter().find(|l| l.starts_with(id)).unwrap();
        line[19..]
            .split(" alloc ")
            .next()
            .unwrap()
            .trim_end()
            .to_owned()
    };
    assert_eq!(state("TBLOCKED"), "blocked by TBLOCKER");
    assert_eq!(state("TPERSON"), "needs person");
    assert_eq!(state("TWAITS"), "pending approval");
    // A parked ticket's allocation of zero is shown as zero.
    assert!(
        standalone
            .iter()
            .any(|l| l.starts_with("TPERSON") && l.contains("alloc    0"))
    );
}

#[test]
fn filers_count_automatic_tickets_of_one_kind() {
    let mut conn = hub::open_in_memory().unwrap();
    for (id, status, closed) in [
        ("TA", "closed", true),
        ("TB", "closed", true),
        ("TC", "open", false),
    ] {
        let metadata = format!(
            "'{{\"ignite_fault\":{{\"category\":\"regression\",\"subject\":\"ui{}@abc{id}\"}}}}'",
            if id == "TC" { ":hand" } else { "" }
        );
        let mut fields = vec![("metadata", metadata.as_str())];
        if closed {
            fields.push(("closed_at", "'2026-11-17T10:00:00Z'"));
        }
        ticket(&conn, id, "bug", status, &fields);
    }
    spend(&conn, "TA", "2026-11-17T09:00:00Z", 1.0, 4.0);
    // A ticket filed by a person is not counted.
    ticket(
        &conn,
        "TPERSON",
        "task",
        "closed",
        &[("closed_at", "'2026-11-17T10:00:00Z'")],
    );
    assert_eq!(
        lines(&ledger(&mut conn, ""), "filers"),
        [
            "regression ui                               3 filed     2 closed with nothing landed  $      4"
        ]
    );
}

#[test]
fn a_failing_part_is_unavailable_and_the_next_part_still_prints() {
    let mut conn = every_class();
    conn.execute_batch("DROP TABLE ticket_releases;").unwrap();
    let reply = ledger(&mut conn, "");
    assert_eq!(
        lines(&reply, "costly"),
        ["unavailable: no such table: ticket_releases"]
    );
    assert!(lines(&reply, "quality")[0].starts_with("2 landings"));
    assert_eq!(lines(&reply, "mix").len(), 5);
}

#[test]
fn a_period_with_no_landings_divides_by_nothing() {
    let reply = ledger(&mut hub::open_in_memory().unwrap(), "");
    assert_eq!(
        lines(&reply, "quality"),
        [
            "0 landings, 0 repair tickets that landed a fix or are still open (0.0 per 100 landings), \
          0 reverts, $0 on repairs ($0 each)"
        ]
    );
    assert!(lines(&reply, "standalone").is_empty());
}

#[test]
fn a_bad_period_is_refused() {
    let mut conn = hub::open_in_memory().unwrap();
    for hours in ["0", "-3", "soon"] {
        let request = Request {
            method: "GET".to_owned(),
            path: "/ledger".to_owned(),
            query: vec![("hours".to_owned(), hours.to_owned())],
            writer: None,
            body: Vec::new(),
            headers: Vec::new(),
        };
        assert_eq!(handle(&mut conn, &request, now()).unwrap().status, 400);
    }
}

/// The hub's database is large and busy, so no query may read `records`, `results`, `metrics`
/// or `transcript_lines`.
#[test]
fn no_query_reads_the_large_tables() {
    let conn = hub::open_in_memory().unwrap();
    for query in QUERIES {
        let mut statement = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {query}"))
            .unwrap();
        let count = statement.parameter_count();
        let values: Vec<String> = (0..count).map(|_| NOW.to_owned()).collect();
        let details: Vec<String> = statement
            .query_map(rusqlite::params_from_iter(values), |row| {
                row.get::<_, String>(3)
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        for detail in &details {
            for word in detail.split(|c: char| !c.is_alphanumeric() && c != '_') {
                assert!(
                    !["records", "results", "metrics", "transcript_lines"].contains(&word),
                    "{query}\nreads {word}: {details:?}"
                );
            }
        }
    }
}
