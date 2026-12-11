use super::*;

fn seed(conn: &Connection, rows: &[(&str, Option<&str>, u32)]) {
    for (id, parent, next_child) in rows {
        conn.execute(
            "INSERT INTO tickets (id, parent, next_child, title, created_at, created_by, \
             updated_at, version) VALUES (?1, ?2, ?3, ?1, 'x', 'x', 'x', 1)",
            params![id, parent, next_child],
        )
        .unwrap();
    }
}

fn ids(conn: &Connection) -> Vec<(String, Option<String>)> {
    let mut statement = conn
        .prepare("SELECT id, parent FROM tickets ORDER BY id")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(|row| row.unwrap())
        .collect()
}

#[test]
fn the_migration_renumbers_moved_tickets_under_their_parents_and_keeps_their_old_ids() {
    let mut conn = crate::hub::open_in_memory().unwrap();
    seed(
        &conn,
        &[
            // A root ticket moved under an epic, with a child of its own.
            ("EME7A", None, 2),
            ("EME7A.1", Some("EME7A"), 1),
            ("TQ44S", None, 114),
            ("TQ44S.113", Some("EME7A"), 2),
            ("TQ44S.113.1", Some("TQ44S.113"), 1),
            // A child whose parent was taken away.
            ("T7PM", None, 3),
            ("T7PM.2.4", None, 1),
            // A child whose parent no longer exists.
            ("TGONE.1", Some("TGONE"), 1),
        ],
    );
    conn.execute(
        "INSERT INTO edges (src, dst, kind) VALUES ('EME7A.1', 'TQ44S.113', 'blocks')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO comments (ticket, n, author, at, text) VALUES ('TQ44S.113', 1, 'a', 'x', 'c')",
        [],
    )
    .unwrap();
    let before = feed::current(&conn).unwrap();
    let transaction = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    renumber_all(&transaction).unwrap();
    transaction.commit().unwrap();

    assert!(violations(&conn).unwrap().is_empty(), "{:?}", ids(&conn));
    let resolve = |name: &str| crate::hub::tickets::resolve(&conn, name).unwrap().unwrap();
    assert_eq!(resolve("TQ44S.113").as_str(), "EME7A.2");
    assert_eq!(resolve("TQ44S.113.1").as_str(), "EME7A.2.1");
    let detached = resolve("T7PM.2.4");
    assert!(detached.as_str().starts_with('T') && !detached.as_str().contains('.'));
    let orphan = resolve("TGONE.1");
    assert!(!orphan.as_str().contains('.'), "{orphan}");
    let next: u32 = conn
        .query_row(
            "SELECT next_child FROM tickets WHERE id = 'EME7A'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(next, 3);
    let dst: String = conn
        .query_row("SELECT dst FROM edges WHERE src = 'EME7A.1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(dst, "EME7A.2");
    let commented: String = conn
        .query_row("SELECT ticket FROM comments", [], |r| r.get(0))
        .unwrap();
    assert_eq!(commented, "EME7A.2");
    // Each renamed ticket is announced at one new feed position, for the mirrors.
    let announced: i64 = conn
        .query_row(
            "SELECT count(*) FROM feed WHERE seq = ?1 AND kind = 'ticket'",
            [before.0 as i64 + 1],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(announced, 4);
}

#[test]
fn a_detached_justiciar_id_keeps_its_j() {
    assert_eq!(root_letter("JX8K2.1", false), 'J');
    assert_eq!(root_letter("JX8K2.1", true), 'J');
    assert_eq!(root_letter("IP4R7.1", false), 'I');
    assert_eq!(root_letter("IP4R7.1", true), 'I');
}

#[test]
fn the_migration_leaves_a_tree_that_follows_the_rule_alone() {
    let mut conn = crate::hub::open_in_memory().unwrap();
    seed(&conn, &[("EA", None, 2), ("EA.1", Some("EA"), 1)]);
    let before = feed::current(&conn).unwrap();
    let transaction = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    renumber_all(&transaction).unwrap();
    transaction.commit().unwrap();
    assert_eq!(
        ids(&conn),
        [
            ("EA".to_owned(), None),
            ("EA.1".to_owned(), Some("EA".to_owned()))
        ]
    );
    assert_eq!(feed::current(&conn).unwrap(), before);
}

/// Every hub column named `ticket` or ending in `_ticket`, as `(table, column)`.
fn ticket_columns(conn: &Connection) -> Vec<(String, String)> {
    let mut statement = conn
        .prepare(
            "SELECT m.name, c.name FROM sqlite_schema AS m, pragma_table_info(m.name) AS c \
             WHERE m.type = 'table' AND m.name != 'tickets' \
             AND (c.name = 'ticket' OR c.name LIKE '%\\_ticket' ESCAPE '\\') \
             ORDER BY m.name, c.name",
        )
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(|row| row.unwrap())
        .collect()
}

#[test]
fn every_ticket_column_is_renamed_on_a_move_or_kept_on_purpose() {
    let conn = crate::hub::open_in_memory().unwrap();
    let listed = |table: &str, column: &str| {
        ID_COLUMNS
            .iter()
            .chain(KEPT_COLUMNS)
            .any(|(t, c)| *t == table && *c == column)
    };
    let missing: Vec<_> = ticket_columns(&conn)
        .into_iter()
        .filter(|(table, column)| !listed(table, column))
        .collect();
    assert!(
        missing.is_empty(),
        "these columns hold a ticket ID but are in neither ID_COLUMNS nor KEPT_COLUMNS in \
         renumber.rs, so moving a ticket would leave their rows under its old ID: {missing:?}"
    );
}

fn apply_ops(conn: &mut Connection, ops: &serde_json::Value) -> Vec<String> {
    let request: ignite_core::protocol::tickets::BatchRequest =
        serde_json::from_value(json!({ "ops": ops })).unwrap();
    let now = ignite_core::time::Timestamp::parse("2026-12-11T12:00:00.000Z").unwrap();
    match crate::hub::batch::apply(conn, &request, "worker", "m-test", now).unwrap() {
        crate::hub::batch::BatchOutcome::Applied(reply) => {
            reply.results.iter().map(|r| r.id.to_string()).collect()
        }
        crate::hub::batch::BatchOutcome::Conflict(conflict) => panic!("conflict: {conflict:?}"),
    }
}

fn attach(conn: &mut Connection, id: &str, name: &str) {
    let bytes = b"GIF89a\x01\x00\x01\x00";
    let ticket = TicketId::new(id).unwrap();
    let upload = crate::hub::attachments::Upload {
        ticket: &ticket,
        name,
        sha256: "00",
        image: ignite_core::protocol::attachments::sniff(bytes).unwrap(),
        bytes: bytes.len() as u64,
        caption: None,
    };
    let now = ignite_core::time::Timestamp::parse("2026-12-11T12:00:00.000Z").unwrap();
    crate::hub::attachments::insert(conn, &upload, "tester", now).unwrap();
}

fn attachment_names(conn: &Connection, id: &str) -> Vec<String> {
    crate::hub::attachments::list(conn, id)
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect()
}

#[test]
fn a_moved_ticket_keeps_its_attachments() {
    let mut conn = crate::hub::open_in_memory().unwrap();
    let ids = apply_ops(
        &mut conn,
        &json!([
            {"op": "create", "fields": {"title": "Intake", "type": "epic", "priority": 2}},
            {"op": "create", "fields": {"title": "Bugs", "type": "epic", "priority": 2}},
        ]),
    );
    let (intake, bugs) = (&ids[0], &ids[1]);
    let report = &apply_ops(
        &mut conn,
        &json!([{"op": "create", "fields": {"title": "Report", "parent": intake, "priority": 2}}]),
    )[0];
    attach(&mut conn, report, "screenshot.png");

    let moved = &apply_ops(
        &mut conn,
        &json!([{"op": "update", "id": report, "set": {"parent": bugs}}]),
    )[0];

    assert_ne!(moved, report);
    assert_eq!(attachment_names(&conn, moved), ["screenshot.png"]);
    assert!(attachment_names(&conn, report).is_empty());
}

#[test]
fn the_migration_gives_rows_left_under_an_old_id_the_current_one() {
    let mut conn = crate::hub::open_in_memory().unwrap();
    seed(
        &conn,
        &[("EB", None, 2), ("EB.1", Some("EB"), 1), ("TX", None, 1)],
    );
    // A report moved from `EA.85` to `EB.1` before attachments followed a move.
    conn.execute(
        "INSERT INTO aliases (alias, id) VALUES ('ea.85', 'EB.1')",
        [],
    )
    .unwrap();
    attach(&mut conn, "EA.85", "screenshot.png");
    attach(&mut conn, "TX", "other.png");
    let transaction = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    follow_aliases(&transaction).unwrap();
    transaction.commit().unwrap();

    assert_eq!(attachment_names(&conn, "EB.1"), ["screenshot.png"]);
    assert!(attachment_names(&conn, "EA.85").is_empty());
    assert_eq!(attachment_names(&conn, "TX"), ["other.png"]);
}
