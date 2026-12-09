use ignite_core::protocol::hub::CheckState;

use super::{drop_rows, renamed};
use crate::hub::{self, checks, rows};

fn listed(conn: &mut rusqlite::Connection, names: &[&str]) {
    let rows: Vec<rows::Check> = names
        .iter()
        .map(|name| rows::Check {
            name: (*name).to_owned(),
            family: "rust".to_owned(),
            kind: "regression".to_owned(),
            state: "on".to_owned(),
            check_group: "group".to_owned(),
        })
        .collect();
    checks::upsert(conn, &rows).unwrap();
}

#[test]
fn only_a_check_with_a_counterpart_under_the_new_prefix_counts_as_renamed() {
    let mut conn = hub::open_in_memory().unwrap();
    listed(
        &mut conn,
        &[
            "rust:old_cards::a",
            "rust:new_cards::a",
            "rust:old_cards::lonely",
            "rust:other::a",
        ],
    );
    assert_eq!(
        renamed(&conn, "old_", "new_").unwrap(),
        vec![(
            "rust:old_cards::a".to_owned(),
            "rust:new_cards::a".to_owned()
        )]
    );
    assert!(renamed(&conn, "", "new_").unwrap().is_empty());
    assert!(renamed(&conn, "old_", "old_").unwrap().is_empty());
}

#[test]
fn dropping_a_renamed_check_leaves_its_counterpart_alone() {
    let mut conn = hub::open_in_memory().unwrap();
    listed(&mut conn, &["rust:old_cards::a", "rust:new_cards::a"]);
    checks::set_state(&conn, "rust:old_cards::a", CheckState::Off).unwrap();
    checks::set_state(&conn, "rust:new_cards::a", CheckState::Off).unwrap();
    for name in ["rust:old_cards::a", "rust:new_cards::a"] {
        conn.execute(
            "INSERT INTO flaky (check_name, hash, commit_sha, machine, at)
             VALUES (?1, 'h', 'c', 'm', '2026-12-01T00:00:00.000Z')",
            [name],
        )
        .unwrap();
    }

    drop_rows(&conn, &["rust:old_cards::a".to_owned()]).unwrap();

    let left: Vec<String> = conn
        .prepare("SELECT name FROM checks ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(left, vec!["rust:new_cards::a"]);
    let flaky: i64 = conn
        .query_row("SELECT COUNT(*) FROM flaky", [], |row| row.get(0))
        .unwrap();
    assert_eq!(flaky, 1);
}
