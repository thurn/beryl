//! What a heartbeat's reply says about the machine's build tickets, and how an order to shed
//! and a finished shed reach the hub (see `ignite_core::protocol::hub::shed`).

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::dispatch_pressure::DispatchPressure;
use ignite_core::protocol::hub::stop::StopOrder;
use ignite_core::protocol::tickets::Status;
use ignite_store::hub::{fleet, fleet_settings, tickets};

use super::tests::{at, claim, file, open, post, register, release};

/// A heartbeat with a sample from a machine with 6 shared cores, a limit of 2 build tickets.
fn sampled_beat() -> Value {
    let pressure = DispatchPressure {
        build_slots: 6,
        build_slots_free: 6,
        ..DispatchPressure::default()
    };
    json!({"machine": "m-1", "version": "d97ed0e", "workers": [], "sample": {
        "pressure": pressure, "reclaimable": null, "cpu_percent": null, "queued_cores": 0,
        "swap_used_mb": null, "idle_workers": 0, "room": {"start": 0, "providers": []},
        "free_ticket_trees": 0, "admit_cores": 6, "draining": false, "shared_failure": null,
    }})
}

fn beat(conn: &mut Connection, body: &Value, seconds: f64) -> Value {
    let (status, reply) = post(conn, "/machines/heartbeat", body, at(seconds));
    assert_eq!(status, 200, "{reply}");
    reply
}

#[test]
fn a_sampled_heartbeat_reports_both_tickets_held_by_one_desktop_session() {
    let mut conn = open();
    register(&mut conn);
    let ids = file(
        &mut conn,
        &[
            ("one", &[], &[]),
            ("two", &[], &[]),
            ("fix", &["justiciar"], &[]),
        ],
    );
    for (n, (id, session)) in ids
        .iter()
        .zip(["local_a", "local_a", "local_c"])
        .enumerate()
    {
        let mut body = claim(id.as_str(), session);
        body["tree"] = json!(format!("tree-{n}"));
        let (status, reply) = post(&mut conn, "/claims", &body, at(n as f64));
        assert_eq!(status, 200, "{reply}");
    }

    let reply = beat(&mut conn, &sampled_beat(), 10.0);

    let held = &reply["build_tickets"];
    assert_eq!(held["limit"], 2, "{reply}");
    let tickets: Vec<&str> = held["tickets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|held| held["ticket"].as_str().unwrap())
        .collect();
    assert_eq!(tickets, [ids[2].as_str(), ids[1].as_str(), ids[0].as_str()]);
    assert_eq!(held["tickets"][0]["master_blocker"], true);
    assert_eq!(held["tickets"][1]["session"], "local_a");
    assert_eq!(held["tickets"][2]["session"], "local_a");
    let plain = json!({"machine": "m-1", "version": "d97ed0e", "workers": []});
    assert!(beat(&mut conn, &plain, 11.0).get("build_tickets").is_none());

    let mut body = release(ids[1].as_str(), "local_a");
    body["cause"] = json!("shed");
    body["branch"] = json!(format!("saved/{}", ids[1]));
    assert_eq!(post(&mut conn, "/release", &body, at(12.0)).0, 200);
    let reply = beat(&mut conn, &sampled_beat(), 13.0);
    let held = reply["build_tickets"]["tickets"].as_array().unwrap();
    assert_eq!(held.len(), 2, "{reply}");
    assert_eq!(held[1]["ticket"], ids[0].as_str());
    assert_eq!(held[1]["session"], "local_a");
    let shed = ignite_store::hub::tickets::load(&conn, ids[1].as_str())
        .unwrap()
        .unwrap();
    assert_eq!(shed.status, ignite_core::protocol::tickets::Status::Open);
    assert_eq!(shed.metadata["saved_branch"], body["branch"]);
}

#[test]
fn a_cli_session_can_retry_its_claim_but_cannot_take_a_second_ticket() {
    let mut conn = open();
    register(&mut conn);
    let ids = file(&mut conn, &[("one", &[], &[]), ("two", &[], &[])]);
    let session = "cli-codex-00000001";
    let first = claim(ids[0].as_str(), session);
    let second = claim(ids[1].as_str(), session);
    let adhoc =
        json!({"summary": "new work", "machine": "m-1", "session": session, "tree": "tree-02"});

    for (body, status) in [(&first, 200), (&first, 200), (&second, 409), (&adhoc, 409)] {
        assert_eq!(post(&mut conn, "/claims", body, at(1.0)).0, status);
    }
    assert_eq!(
        post(
            &mut conn,
            "/release",
            &release(ids[0].as_str(), session),
            at(2.0)
        )
        .0,
        200
    );
    assert_eq!(post(&mut conn, "/claims", &second, at(3.0)).0, 200);
}

#[test]
fn an_order_rides_the_next_sampled_heartbeat_once_and_a_shed_is_a_fleet_change() {
    let mut conn = open();
    register(&mut conn);
    let order = json!({"machine": "jarvis", "to": 1, "by": "cli-claude-incident"});
    assert_eq!(post(&mut conn, "/shed", &order, at(1.0)).0, 200);
    let unknown = json!({"machine": "nowhere", "by": "the operator"});
    assert_eq!(post(&mut conn, "/shed", &unknown, at(1.0)).0, 404);

    let plain = json!({"machine": "m-1", "version": "d97ed0e", "workers": []});
    assert!(
        beat(&mut conn, &plain, 2.0).get("shed").is_none(),
        "only with a sample"
    );
    assert_eq!(beat(&mut conn, &sampled_beat(), 3.0)["shed"], order);
    assert!(
        beat(&mut conn, &sampled_beat(), 4.0).get("shed").is_none(),
        "delivered once"
    );

    let done = json!({"machine": "m-1", "summary": "shed T1: held 3 of limit 2 build tickets"});
    assert_eq!(post(&mut conn, "/shed/done", &done, at(5.0)).0, 200);
    let changes = fleet_settings::changes(&conn, 1).unwrap();
    assert_eq!(changes[0].actor, "jarvis");
    assert_eq!(
        changes[0].summary,
        "shed T1: held 3 of limit 2 build tickets"
    );
}

#[test]
fn a_stop_rides_the_next_heartbeat_of_the_machine_holding_the_ticket_once() {
    let mut conn = open();
    register(&mut conn);
    let ids = file(&mut conn, &[("wrong model", &[], &[])]);
    let id = ids[0].as_str();
    assert_eq!(
        post(&mut conn, "/claims", &claim(id, "local_a"), at(1.0)).0,
        200
    );
    let order = |session: &str| json!({"ticket": id, "session": session, "reason": "wrong model", "by": "the operator"});
    assert_eq!(
        post(&mut conn, "/stop", &order("local_b"), at(2.0)).0,
        409,
        "another session does not hold it"
    );
    assert_eq!(post(&mut conn, "/stop", &order("local_a"), at(2.0)).0, 200);

    let plain = json!({"machine": "m-1", "version": "d97ed0e", "workers": []});
    let ticket = tickets::load(&conn, id).unwrap().unwrap();
    let mut expected = order("local_a");
    expected["claim"] = json!({"version": ticket.version, "tree": ticket.tree});
    assert_eq!(
        beat(&mut conn, &plain, 3.0)["stops"],
        json!([expected]),
        "any heartbeat carries it, with or without a sample"
    );
    assert!(
        beat(&mut conn, &plain, 4.0).get("stops").is_none(),
        "delivered once"
    );
}

#[test]
fn a_targeted_stop_without_a_lease_reopens_the_claim_and_keeps_its_branch() {
    let mut conn = open();
    register(&mut conn);
    let ids = file(&mut conn, &[("orphan", &[], &[]), ("other work", &[], &[])]);
    let orphan = ids[0].as_str();
    let other = ids[1].as_str();
    let owner = "cli-codex-00000001";
    let coworker = "cli-codex-00000002";
    let branch = format!("saved/{orphan}");
    let mut saved = release(orphan, owner);
    saved["branch"] = json!(branch);
    let mut other_claim = claim(other, coworker);
    other_claim["tree"] = json!("tree-02");
    for (path, body) in [
        ("/claims", claim(orphan, owner)),
        ("/release", saved),
        ("/claims", claim(orphan, owner)),
        ("/claims", other_claim),
    ] {
        let (status, reply) = post(&mut conn, path, &body, at(1.0));
        assert_eq!(status, 200, "{reply}");
    }

    let order = json!({
        "ticket": orphan, "session": owner, "reason": "lost lease", "by": "incident commander",
        "discard": true,
    });
    assert_eq!(post(&mut conn, "/stop", &order, at(2.0)).0, 200);
    let report = json!({"machine": "m-1", "version": "d97ed0e", "workers": [
        {"session": owner, "app": "codex", "role": "worker", "state": "stalled", "ticket": orphan},
        {"session": coworker, "app": "codex", "role": "worker", "state": "working", "ticket": other},
    ]});
    let reply = beat(&mut conn, &report, 3.0);
    let delivered: StopOrder = serde_json::from_value(reply["stops"][0].clone()).unwrap();
    let mut missing = json!({
        "machine": "m-2",
        "ticket": delivered.ticket,
        "session": delivered.session,
        "reason": delivered.orphan_comment(),
        "cause": "stopped",
        "recovery": delivered.claim,
    });
    assert_eq!(
        post(&mut conn, "/release/recover", &missing, at(4.0)).0,
        409
    );
    missing["machine"] = json!("m-1");
    let (status, reply) = post(&mut conn, "/release/recover", &missing, at(4.0));
    assert_eq!(status, 200, "{reply}");

    let reopened = tickets::load(&conn, orphan).unwrap().unwrap();
    assert_eq!(reopened.status, Status::Open);
    assert_eq!(reopened.assignee, None);
    assert_eq!(reopened.session, None);
    assert_eq!(reopened.machine, None);
    assert_eq!(reopened.tree, None);
    assert_eq!(reopened.claimed_at, None);
    assert_eq!(reopened.metadata["saved_branch"], branch);
    assert!(tickets::ready(&conn, at(5.0)).unwrap().contains(&ids[0]));
    let comments = tickets::comments(&conn, orphan).unwrap();
    let comment = &comments.last().unwrap().text;
    assert!(comment.contains("Stopped by incident commander: lost lease"));
    assert!(comment.contains("Any existing saved branch was kept"));
    let other_ticket = tickets::load(&conn, other).unwrap().unwrap();
    assert_eq!(other_ticket.status, Status::InProgress);
    assert_eq!(other_ticket.assignee.as_deref(), Some(coworker));
    let workers = fleet::workers(&conn, "m-1").unwrap();
    assert_eq!(workers[0].session, owner);
    assert_eq!(workers[0].ticket, None);
    assert_eq!(workers[0].state, "idle");
    assert_eq!(workers[1].session, coworker);
    assert_eq!(workers[1].ticket.as_deref(), Some(other));
    assert_eq!(workers[1].state, "working");

    // A delayed report cannot release a replacement, even when it reuses the session and tree.
    let (status, replacement) = post(&mut conn, "/claims", &claim(orphan, owner), at(5.0));
    assert_eq!(status, 200, "{replacement}");
    assert_eq!(replacement["saved_branch"], branch);
    assert_eq!(
        post(&mut conn, "/release/recover", &missing, at(6.0)).0,
        409
    );
    let still_held = tickets::load(&conn, orphan).unwrap().unwrap();
    assert_eq!(still_held.status, Status::InProgress);
    assert_eq!(json!(still_held.version), replacement["ticket"]["version"]);
}
