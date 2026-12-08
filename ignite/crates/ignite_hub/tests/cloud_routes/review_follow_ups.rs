use ignite_core::dispatch_pressure::DispatchPressure;
use ignite_core::fleet::ProviderSetting;
use ignite_store::hub::fleet_settings;
use serde_json::{Value, json};

use super::support::*;

fn epic(hubs: &Hubs, title: &str) -> String {
    let receipt = hubs.batch(&json!([
        {"op": "create", "fields": {"title": title, "type": "epic", "status": "open"}}
    ]));
    receipt["results"][0]["id"].as_str().unwrap().to_owned()
}

fn review(hubs: &Hubs, parent: Option<&str>, label: &str) -> String {
    let receipt = hubs.batch(&json!([
        {"op": "create", "parent": parent,
         "fields": {"title": "Review", "labels": [label], "priority": 1}}
    ]));
    receipt["results"][0]["id"].as_str().unwrap().to_owned()
}

fn follow_up(parent: Option<&str>) -> Value {
    json!({"op": "create", "parent": parent, "block_held_review": true,
           "request_key": "finding", "fields": {"title": "Fix the finding"}})
}

fn file(hubs: &Hubs, tokens: &Tokens, batch: &Value) -> Reply {
    hubs.cloud(
        "POST",
        "/tickets",
        Some(&tokens.work),
        &serde_json::to_vec(batch).unwrap(),
    )
}

fn private(hubs: &Hubs, method: &str, path: &str, body: &[u8]) -> Reply {
    let reply = send(
        hubs.private(),
        method,
        path,
        Some(&hubs.machine_token),
        body,
    );
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply
}

fn expect_dispatch(hubs: &Hubs, session: &str, ticket: &str) {
    let request = json!({
        "machine": "m-1", "os": "macos", "free_ticket_trees": 2, "free_cores": 8.0,
        "families": [], "idle_workers": [{"session": session, "app": "claude", "models": ["light", "high"]}],
        "pressure": DispatchPressure {
            build_slots: 2,
            build_slots_free: 2,
            ..DispatchPressure::default()
        },
        "explain": true
    });
    let reply = private(
        hubs,
        "POST",
        "/pj/api/next",
        &serde_json::to_vec(&request).unwrap(),
    )
    .json();
    assert_eq!(reply["ticket"], ticket, "{reply}");
}

#[test]
fn a_cloud_review_files_a_blocking_follow_up_and_dispatch_waits_for_it() {
    let hubs = Hubs::start("review-follow-up");
    let mut conn = hubs.db();
    let mut settings = fleet_settings::settings(&conn).unwrap();
    settings.providers.insert(
        "claude".to_owned(),
        ProviderSetting {
            share: 1,
            ..ProviderSetting::default()
        },
    );
    fleet_settings::put(&mut conn, settings.version, settings, "tester", now()).unwrap();
    let epic = epic(&hubs, "The epic");
    let review = review(&hubs, Some(&epic), "review");
    let existing = hubs.batch(&json!([
        {"op": "create", "parent": epic, "request_key": "finding",
         "fields": {"title": "Earlier work", "status": "closed"}}
    ]));
    let existing = existing["results"][0]["id"].as_str().unwrap();
    hubs.batch(&json!([{"op": "dep_add", "id": review, "on": existing, "kind": "related"}]));
    let tokens = hubs.session(&review);

    let request = json!({"independent": true, "ops": [follow_up(Some(&epic))]});
    let response = file(&hubs, &tokens, &request);
    assert_eq!(response.status, 200, "{}", response.text());
    let receipt = response.json();
    assert_eq!(receipt["results"].as_array().unwrap().len(), 1);
    let fix = receipt["results"][0]["id"].as_str().unwrap();
    assert_ne!(fix, existing);
    let retry = file(&hubs, &tokens, &request);
    assert_eq!(retry.status, 200, "{}", retry.text());
    assert_eq!(retry.json(), receipt);

    let path = format!("/pj/api/tickets/{review}");
    let detail = private(&hubs, "GET", &path, b"").json();
    let edges = detail["edges"].as_array().unwrap();
    assert!(
        edges
            .iter()
            .any(|edge| edge["src"] == review && edge["dst"] == fix && edge["kind"] == "blocks")
    );
    assert!(
        edges.iter().any(|edge| edge["src"] == review
            && edge["dst"] == existing
            && edge["kind"] == "related")
    );
    let edit = file(
        &hubs,
        &tokens,
        &json!({
            "ops": [{"op": "dep_add", "id": review, "on": existing}]
        }),
    );
    assert_eq!(edit.status, 400, "{}", edit.text());
    assert_eq!(
        private(&hubs, "GET", &path, b"").json()["edges"],
        detail["edges"]
    );

    let released = hubs.cloud(
        "POST",
        "/release",
        Some(&tokens.work),
        br#"{"reason":"Wait on the follow-up"}"#,
    );
    assert_eq!(released.status, 200, "{}", released.text());
    assert_eq!(private(&hubs, "GET", &path, b"").json()["ready"], false);
    expect_dispatch(&hubs, "cli-claude-0a1b2c3d", fix);
    hubs.batch(&json!([{"op": "close", "id": fix, "reason": "Fixed"}]));
    assert_eq!(private(&hubs, "GET", &path, b"").json()["ready"], true);
    expect_dispatch(&hubs, "cli-claude-0a1b2c3e", &review);
}

#[test]
fn a_cloud_review_rejects_out_of_epic_and_cyclic_follow_ups_atomically() {
    let hubs = Hubs::start("review-rejections");
    let plan = epic(&hubs, "The plan");
    let other = epic(&hubs, "Another plan");
    let review = review(&hubs, Some(&plan), "review");
    let tokens = hubs.session(&review);
    let unrelated = json!({"op": "create", "fields": {"title": "Ordinary ticket"}});
    let mut explicit = follow_up(Some(&plan));
    explicit["deps"] = json!([{"on": review}]);
    let mut malformed = follow_up(Some(&plan));
    malformed["block_held_review"] = json!(&review);
    let graph = || private(&hubs, "GET", "/pj/api/graph?all=1", b"").json();
    let before = graph();
    for (operation, independent, message) in [
        (follow_up(Some(&plan)), false, "cycle"),
        (explicit, true, "cycle"),
        (follow_up(Some(&other)), true, "outside epic"),
        (follow_up(None), true, "outside epic"),
        (malformed, true, "boolean"),
    ] {
        let reply = file(
            &hubs,
            &tokens,
            &json!({
                "independent": independent, "ops": [unrelated, operation]
            }),
        );
        assert_eq!(reply.status, 400, "{}", reply.text());
        assert!(reply.text().contains(message), "{}", reply.text());
        assert_eq!(
            graph(),
            before,
            "a refused batch must leave the graph intact"
        );
    }
}

#[test]
fn a_cloud_token_can_link_follow_ups_only_to_its_own_eligible_claim() {
    let hubs = Hubs::start("review-claim");
    let plan = epic(&hubs, "The plan");
    let audit = review(&hubs, Some(&plan), "audit");
    let other_review = review(&hubs, Some(&plan), "review");
    let tokens = hubs.session(&audit);
    hubs.db()
        .execute(
            "UPDATE tickets SET status = 'in_progress', assignee = ?1, session = ?1, machine = ?2
         WHERE id = ?3",
            [SESSION, &format!("cloud-{SESSION}"), &other_review],
        )
        .unwrap();
    let request = json!({"independent": true, "ops": [follow_up(Some(&plan))]});
    let reply = file(&hubs, &tokens, &request);
    assert_eq!(reply.status, 400, "{}", reply.text());
    assert!(
        reply.text().contains("Only a held review"),
        "{}",
        reply.text()
    );

    // Reassigning the ticket revokes the token at the listener. Change the recorded session
    // separately to exercise the claim check after authorization has accepted the token.
    hubs.batch(&json!([{"op": "update", "id": audit, "add_labels": ["review"]}]));
    hubs.db()
        .execute(
            "UPDATE tickets SET session = 'cli-claude-0a1b2c3d' WHERE id = ?1",
            [&audit],
        )
        .unwrap();
    let reply = file(&hubs, &tokens, &request);
    assert_eq!(reply.status, 400, "{}", reply.text());
    assert!(reply.text().contains("no longer holds"), "{}", reply.text());
}
