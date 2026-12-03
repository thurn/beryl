//! Meta-tickets on the dashboard: the home page's "Scheduled" section, the schedule on a
//! meta-ticket's page, the link from a copy back to its meta-ticket, and the vizier's page.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::protocol::tickets::BatchRequest;
use ignite_core::time::Timestamp;
use ignite_hub::dashboard::serve::serve;
use ignite_hub::routes::Request;
use ignite_store::hub::{self, batch};

const NOW: &str = "2026-11-17T12:00:00.000Z";

fn page(conn: &Connection, path: &str) -> String {
    let request = Request {
        method: "GET".to_owned(),
        path: path.to_owned(),
        query: Vec::new(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let reply = serve(conn, &request, "proj", Timestamp::parse(NOW).unwrap()).unwrap();
    assert_eq!(reply.status, 200, "{path}");
    String::from_utf8(reply.body).unwrap()
}

fn apply(conn: &mut Connection, op: &Value) -> String {
    apply_as(conn, "Derek", op)
}

fn apply_as(conn: &mut Connection, actor: &str, op: &Value) -> String {
    let request: BatchRequest = serde_json::from_value(json!({"ops": [op]})).unwrap();
    match batch::apply(
        conn,
        &request,
        actor,
        "m-test",
        Timestamp::parse(NOW).unwrap(),
    ) {
        Ok(batch::BatchOutcome::Applied(reply)) => reply.results[0].id.to_string(),
        other => panic!("{op}: {other:?}"),
    }
}

#[test]
fn a_meta_ticket_shows_its_schedule_and_its_copies_link_back() {
    let mut conn = hub::open_in_memory().unwrap();
    let meta = apply(
        &mut conn,
        &json!({"op": "create", "fields": {"title": "Sweep stale tickets", "type": "meta",
                                           "every_hours": 6}}),
    );
    assert!(meta.starts_with('M'), "{meta}");

    let home = page(&conn, "/");
    assert!(home.contains("id=\"scheduled\""), "{home}");
    assert!(home.contains(&format!("href=\"/{meta}\"")));

    let detail = page(&conn, &format!("/{meta}"));
    assert!(detail.contains("6 hours"));
    assert!(detail.contains("Next copy"));
    // No copy yet, so the first is due at the meta-ticket's creation.
    assert!(
        detail.contains("datetime=\"2026-11-17T12:00:00"),
        "{detail}"
    );

    let copy = apply(
        &mut conn,
        &json!({"op": "create", "parent": meta, "fields": {"title": "Sweep stale tickets"}}),
    );
    let detail = page(&conn, &format!("/{meta}"));
    assert!(detail.contains("When the open copy closes"));
    let copy_page = page(&conn, &format!("/{copy}"));
    assert!(copy_page.contains("Schedule"), "{copy_page}");

    apply(
        &mut conn,
        &json!({"op": "update", "id": meta, "set": {"status": "deferred"}}),
    );
    assert!(page(&conn, &format!("/{meta}")).contains("Paused"));
}

/// The vizier's page finds the meta-ticket labelled `vizier` and shows the operator's latest
/// comment with its answer, the vizier's open proposal, the running round, what the round's
/// session did to other tickets, and the notes with their section names as headings.
#[test]
fn the_vizier_page_shows_rounds_actions_orders_and_notes() {
    let mut conn = hub::open_in_memory().unwrap();
    assert!(page(&conn, "/vizier").contains("No scheduled ticket is labelled vizier"));
    // Every page's navigation links the vizier's page.
    assert!(page(&conn, "/").contains("href=\"/vizier\""));

    let meta = apply(
        &mut conn,
        &json!({"op": "create", "fields": {"title": "Vizier round", "type": "meta",
                "every_hours": 2, "labels": ["vizier"],
                "notes": "Comments read through: none\n\nStanding orders\n- Cloud first"}}),
    );
    let promoted = apply(
        &mut conn,
        &json!({"op": "create", "fields": {"title": "Old idea"}}),
    );
    let stale = apply(
        &mut conn,
        &json!({"op": "create", "fields": {"title": "Stale idea"}}),
    );
    apply(
        &mut conn,
        &json!({"op": "comment", "id": meta, "text": "Put cloud workers first."}),
    );
    let round = apply(
        &mut conn,
        &json!({"op": "create", "parent": meta, "fields": {"title": "Vizier round"}}),
    );
    let session = "cli-claude-0a1b2c3d";
    conn.execute(
        "UPDATE tickets SET status = 'in_progress', session = ?1, assignee = ?1,
                claimed_at = '2026-11-17T11:30:00.000Z' WHERE id = ?2",
        rusqlite::params![session, round],
    )
    .unwrap();
    let filed = apply_as(
        &mut conn,
        session,
        &json!({"op": "create", "fields": {"title": "Faster cloud launches"}}),
    );
    apply_as(
        &mut conn,
        session,
        &json!({"op": "update", "id": promoted, "set": {"allocation": 300}}),
    );
    apply_as(
        &mut conn,
        session,
        &json!({"op": "close", "id": stale, "reason": "stale"}),
    );
    apply_as(
        &mut conn,
        session,
        &json!({"op": "create", "fields": {"title": "Raise the General weight",
                "labels": ["proposal", "needs:person"]}}),
    );

    let vizier = page(&conn, "/vizier");
    assert!(vizier.contains("Your latest order"), "{vizier}");
    assert!(vizier.contains("Put cloud workers first."));
    assert!(vizier.contains("Not answered yet"));
    assert!(vizier.contains("Open proposal"));
    assert!(vizier.contains("Raise the General weight"));
    assert!(vizier.contains("Running"));
    assert!(vizier.contains(&format!("href=\"/{round}\"")));
    assert!(vizier.contains("Faster cloud launches"));
    assert!(vizier.contains("Filed"));
    assert!(vizier.contains("Allocation default → 300"), "{vizier}");
    assert!(vizier.contains("Stale idea"));
    assert!(vizier.contains("Closed"));
    assert!(vizier.contains(&format!("href=\"/{filed}\"")));
    assert!(vizier.contains("<h4>Standing orders</h4>"), "{vizier}");
    assert!(vizier.contains("Cloud first"));

    apply_as(
        &mut conn,
        session,
        &json!({"op": "comment", "id": meta, "text": "Done: promoted the cloud tickets."}),
    );
    assert!(page(&conn, "/vizier").contains("Answered"));
}
