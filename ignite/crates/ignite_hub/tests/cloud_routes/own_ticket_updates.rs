//! An epic's design often tells a worker to file follow-ups and lower its own ticket's reserve
//! of unfiled work in one batch. Before the cloud creation route took `update` operations, a
//! cloud session could do only the first half, and the epic counted the reserve twice until a
//! person lowered it by hand.

use super::*;

fn ticket(hubs: &Hubs, id: &str) -> Value {
    send(
        hubs.private(),
        "GET",
        &format!("/pj/api/tickets/{id}"),
        Some(&hubs.machine_token),
        b"",
    )
    .json()
}

#[test]
fn a_session_updates_its_own_ticket_in_a_batch_with_a_create_and_no_other() {
    let hubs = Hubs::start("own-updates");
    let epic = hubs.create("The epic", None);
    let id = hubs.create("Cloud work", Some(&epic));
    let other = hubs.create("Someone else's", Some(&epic));
    hubs.batch(&json!([
        {"op": "update", "id": id, "set": {"unfiled_minutes": 240}}
    ]));
    let tokens = hubs.session(&id);
    let file = |batch: Value| {
        hubs.cloud(
            "POST",
            "/tickets",
            Some(&tokens.work),
            batch.to_string().as_bytes(),
        )
    };

    // A follow-up under the same epic and the lowered reserve go in one batch.
    let filed = file(json!({"ops": [
        {"op": "create", "parent": epic, "fields": {"title": "Follow-up"}},
        {"op": "update", "id": id,
         "set": {"unfiled_minutes": 60, "estimate_minutes": 45, "notes": "Filed the follow-up."},
         "add_labels": ["found-late"]},
    ]}));
    assert_eq!(filed.status, 200, "{}", filed.text());
    let new = filed.json()["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(ticket(&hubs, &new)["parent"], epic.as_str());
    let own = ticket(&hubs, &id);
    assert_eq!(own["unfiled_minutes"], 60, "{own}");
    assert_eq!(own["estimate_minutes"], 45, "{own}");
    assert_eq!(own["notes"], "Filed the follow-up.");
    assert!(own["labels"].to_string().contains("found-late"), "{own}");

    // Another ticket, a field a worker does not revise, a policy label or the metadata refuse
    // the whole batch, so its create files nothing.
    let refusals = [
        json!({"op": "update", "id": other, "set": {"unfiled_minutes": 0}}),
        json!({"op": "update", "id": id, "set": {"allocation": 3}}),
        json!({"op": "update", "id": id, "set": {"priority": 0}}),
        json!({"op": "update", "id": id, "set": {"parent": null}}),
        json!({"op": "update", "id": id, "add_labels": ["tier:fable"]}),
        json!({"op": "update", "id": id, "remove_labels": ["needs:gpu"]}),
        json!({"op": "update", "id": id, "set_meta": {"held": true}}),
        json!({"op": "update", "id": "$0", "set": {"unfiled_minutes": 0}}),
    ];
    for update in refusals {
        let refused = file(json!({"ops": [
            {"op": "create", "fields": {"title": "Never filed"}},
            update,
        ]}));
        assert_eq!(refused.status, 400, "{update}: {}", refused.text());
    }
    let never: i64 = hubs
        .db()
        .query_row(
            "SELECT COUNT(*) FROM tickets WHERE title = 'Never filed'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(never, 0);
    assert_eq!(ticket(&hubs, &other)["unfiled_minutes"], Value::Null);
    let own = ticket(&hubs, &id);
    assert_eq!(own["unfiled_minutes"], 60, "{own}");
    assert_eq!(own["allocation"], Value::Null, "{own}");
}
