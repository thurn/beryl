use rusqlite::{Connection, params};

use ignite_core::time::Timestamp;

use super::{EVERY_SECONDS, refresh, stored};
use crate::hub::{self, checks};

/// Stores a command of `family` that cost `billions` and stored `count` results.
fn command(conn: &Connection, family: &str, id: i64, count: u32, billions: f64) {
    conn.execute(
        "INSERT INTO records (id, machine, verb, class, family, queued_s, wall_s, cpu_s,
                              instructions, peak_mb, ignite, at)
         VALUES (?1, 'm-1', 'tip', 'tip', ?2, 0, 1, ?3, ?4, 0, 'x', '2026-11-01T00:00:00Z')",
        params![id, family, billions / 17.0, billions * 1e9],
    )
    .unwrap();
    for n in 0..count {
        conn.execute(
            "INSERT INTO results (check_name, hash, platform, outcome, machine, record, at,
                                  last_lookup)
             VALUES (?1, ?2, '', 'pass', 'm-1', ?3, 'x', 'x')",
            params![format!("{family}:c{n}"), format!("{id}"), id],
        )
        .unwrap();
    }
}

fn billions(conn: &Connection) -> f64 {
    checks::startup(conn, "oracle").unwrap().billions.unwrap()
}

/// Requests read the start-up upkeep stored, which it measures again only once an hour.
#[test]
fn the_stored_start_up_is_used_until_upkeep_measures_again_an_hour_later() {
    let conn = hub::open_in_memory().unwrap();
    checks::register(&conn, "oracle:c0").unwrap();
    for (id, count) in [(1, 30), (2, 50), (3, 30), (4, 50), (5, 40), (6, 50)] {
        command(&conn, "oracle", id, count, 720.0 + 1.2 * f64::from(count));
    }
    // Before upkeep measures, a request measures for itself.
    assert_eq!(stored(&conn, "oracle").unwrap(), None);
    assert!((billions(&conn) - 720.0).abs() < 1e-6);

    let now: Timestamp = "2026-11-02T00:00:00Z".parse().unwrap();
    assert!(refresh(&conn, now).unwrap());
    assert!(stored(&conn, "oracle").unwrap().is_some());

    // Newer commands with a dearer start-up change nothing until the hour has passed.
    for (id, count) in [(7, 30), (8, 50), (9, 30), (10, 50), (11, 40), (12, 50)] {
        command(&conn, "oracle", id, count, 900.0 + 1.2 * f64::from(count));
    }
    let soon = now.plus_seconds(EVERY_SECONDS - 1.0);
    assert!(!refresh(&conn, soon).unwrap());
    assert!((billions(&conn) - 720.0).abs() < 1e-6);
    assert!(refresh(&conn, now.plus_seconds(EVERY_SECONDS)).unwrap());
    assert!(billions(&conn) > 720.0 + 1.0);
}
