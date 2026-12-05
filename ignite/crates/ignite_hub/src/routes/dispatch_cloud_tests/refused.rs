//! `[pool.cloud] refuse_paths`: the cloud is not offered, and the operator cannot launch there,
//! a ticket that names a file matching one or whose saved branch changes one, since the families
//! that check those files are skipped in a container. The fixture refuses `refused/**`.

use super::*;

#[test]
fn a_ticket_naming_a_refused_path_is_neither_dispatched_nor_launched_in_the_cloud() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    let refused = ticket(&mut conn, "refused work", &[], "refused/src/view.rs");
    let reply = ask(&mut conn, "m-1", true, at(0.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    let (status, reply) = manual_launch(&mut conn, "thurn", &refused, at(1.0));
    assert_eq!(status, 409, "{reply}");
    assert!(reply.to_string().contains("refused/src/view.rs"), "{reply}");
    // An engine ticket still reaches the cloud.
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/lib.rs");
    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert_eq!(reply["ticket"], engine.as_str(), "{reply}");
}

#[test]
fn a_ticket_whose_saved_branch_changes_a_refused_path_stays_off_the_cloud() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    // The ticket's text names only engine code, so the cloud would take it on its text alone.
    let resumed = ticket(&mut conn, "resumed work", &[], "engine/src/lib.rs");
    let claim = super::super::tests::claim(resumed.as_str(), "local_a");
    assert_eq!(post(&mut conn, "/claims", &claim, at(0.0)).0, 200);
    // A fleet worker saved work that also changed a refused file, and released the ticket.
    let saved = ["engine/src/lib.rs", "refused/src/view.rs"];
    let mut release = super::super::tests::release(resumed.as_str(), "local_a");
    release["branch"] = json!(format!("ignite/{resumed}"));
    release["files"] = json!(saved);
    assert_eq!(post(&mut conn, "/release", &release, at(1.0)).0, 200);
    let row = hub::tickets::load(&conn, resumed.as_str())
        .unwrap()
        .unwrap();
    assert_eq!(row.metadata["saved_files"], json!(saved));

    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    let (status, reply) = manual_launch(&mut conn, "thurn", &resumed, at(3.0));
    assert_eq!(status, 409, "{reply}");
    assert!(
        reply
            .to_string()
            .contains("saved branch changes refused/src/view.rs"),
        "{reply}"
    );
    // A fleet machine still takes it.
    let reply = ask(&mut conn, "m-1", false, at(4.0));
    assert_eq!(reply["ticket"], resumed.as_str(), "{reply}");
}

fn declare_with_client_test(conn: &Connection) {
    let manifest = r#"
[family.rust]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["engine/**"]

[family.client-test]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["engine/**", "client/**"]
"#;
    let manifest =
        Manifest::from_files(&[(PathBuf::from("checks.toml"), manifest.to_owned())]).unwrap();
    super::super::publish_check_families(conn, &manifest).unwrap();
}

fn set_cloud_skip(conn: &Connection, family: &str, skip: bool) {
    let mut routing = Routing::load(conn).unwrap();
    let cloud = routing.cloud.as_mut().unwrap();
    if skip {
        cloud
            .skips
            .insert(family.to_owned(), "unavailable in container".to_owned());
    } else {
        cloud.skips.remove(family);
    }
    routing.publish(conn).unwrap();
}

fn flaky_client_test(conn: &mut Connection, title: &str) -> TicketId {
    let id = file(
        conn,
        &[(title, &["flaky", "check:client-test", "hub"], &[])],
    )
    .remove(0);
    let metadata = json!({
        "ignite_fault": {"category": "flaky-always", "subject": "client-test", "platform": ""},
        "ignite_checks": ["client-test:close::leaves_no_threads"],
    });
    conn.execute(
        "UPDATE tickets SET cores = 1, body = 'Fix the flaky close check.', metadata = ?2
         WHERE id = ?1",
        rusqlite::params![id.as_str(), metadata.to_string()],
    )
    .unwrap();
    id
}

#[test]
fn a_flaky_check_repair_requires_its_family_in_automatic_and_manual_cloud_dispatch() {
    let mut conn = hub_with_cloud();
    declare_with_client_test(&conn);
    set_cloud_skip(&conn, "client-test", true);
    set_cloud(&mut conn, true, 4);

    // Flaky client-test fault with no source path in its text: both automatic and manual cloud
    // dispatch refuse it while client-test is unavailable, naming the family.
    let flaky = flaky_client_test(&mut conn, "Always-set checks flake in client-test");
    let reply = ask(&mut conn, "m-1", true, at(0.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    assert!(
        refusal(&reply).contains("client-test"),
        "expected automatic refusal to name client-test, got: {reply}"
    );
    let (status, reply) = manual_launch(&mut conn, "thurn", &flaky, at(1.0));
    assert_eq!(status, 409, "{reply}");
    let error = reply["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("client-test"),
        "expected manual refusal to name client-test, got: {reply}"
    );

    // An ordinary engine ticket whose files feed the skipped client-test family still defers it
    // on automatic cloud dispatch.
    let engine_auto = ticket(&mut conn, "engine auto", &[], "engine/src/rules.rs");
    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert_eq!(reply["ticket"], engine_auto.as_str(), "{reply}");

    // Once the cloud offers client-test, automatic cloud dispatch accepts the flaky repair.
    set_cloud_skip(&conn, "client-test", false);
    let reply = ask(&mut conn, "m-1", true, at(3.0));
    assert_eq!(reply["ticket"], flaky.as_str(), "{reply}");

    // Manual cloud launch also defers client-test for an ordinary engine ticket while skipped,
    // and accepts a flaky client-test repair once the cloud offers client-test.
    set_cloud_skip(&conn, "client-test", true);
    let engine_manual = ticket(&mut conn, "engine manual", &[], "engine/src/rules.rs");
    let (status, reply) = manual_launch(&mut conn, "thurn", &engine_manual, at(4.0));
    assert_eq!(status, 200, "{reply}");

    set_cloud_skip(&conn, "client-test", false);
    let flaky_manual = flaky_client_test(&mut conn, "Second flaky client-test");
    let (status, reply) = manual_launch(&mut conn, "thurn", &flaky_manual, at(5.0));
    assert_eq!(status, 200, "{reply}");
}
