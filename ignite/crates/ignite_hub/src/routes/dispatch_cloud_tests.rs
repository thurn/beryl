//! Dispatch for the cloud pseudo-machine under the fleet's cloud policy, and capability needs
//! deciding which machines may take a ticket.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::config::{Capabilities, CloudPool};
use ignite_core::fleet::CloudPolicy;
use ignite_core::ids::TicketId;
use ignite_core::manifest::Manifest;
use ignite_core::time::Timestamp;
use ignite_store::hub;

use super::families::routing::Routing;
use super::tests::{Parent, at, file, file_under, free, open, post, register, start};

/// Two macOS machines, `jarvis` (`m-1`, the cloud's launcher) and `multivac` (`m-2`, which
/// lacks `gpu`), both offering the capabilities `arena`, `bench` and `fleet`; a Linux-capable
/// `rust` family for `engine/**`, a macOS-only `mac` family for `client/**` and a Linux-capable
/// `bench` family for `bench/**` that the cloud skips; `ignite/**` needing `fleet`; and a cloud
/// that offers no capability. No machine offers `person`.
fn hub_with_cloud() -> Connection {
    let mut conn = open();
    register(&mut conn);
    let second = json!({"machine": "m-2", "name": "multivac", "os": "macos",
                        "cores": 18, "memory_mb": 65536, "families": [], "version": "v"});
    assert_eq!(
        post(&mut conn, "/machines/register", &second, start()).0,
        200
    );
    let manifest = r#"
[family.rust]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["engine/**"]

[family.mac]
kind = "regression"
adapter = "jsonl"
platforms = ["macos"]
list = "list"
run = "run"
inputs = ["client/**"]

[family.bench]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["bench/**"]
"#;
    let manifest =
        Manifest::from_files(&[(PathBuf::from("checks.toml"), manifest.to_owned())]).unwrap();
    super::publish_check_families(&conn, &manifest).unwrap();
    let names = ["arena", "bench", "fleet", "gpu", "person"]
        .map(|name| (name.to_owned(), format!("the {name}")));
    Routing {
        capabilities: Capabilities {
            paths: BTreeMap::from([("ignite/**".to_owned(), "fleet".to_owned())]),
            names: names.into_iter().collect(),
            release_source: None,
        },
        lacks: BTreeMap::from([
            ("jarvis".to_owned(), vec!["person".to_owned()]),
            (
                "multivac".to_owned(),
                vec!["gpu".to_owned(), "person".to_owned()],
            ),
        ]),
        cloud: Some(CloudPool {
            launcher: "jarvis".to_owned(),
            environment: "env_test".to_owned(),
            repository: "https://example.com/repository".to_owned(),
            skips: BTreeMap::from([("bench".to_owned(), "needs stable timing".to_owned())]),
            refuse_paths: vec!["refused/**".to_owned()],
            offers: Vec::new(),
            cores: 4,
            tree_ceiling_gb: None,
            repack_paths: Vec::new(),
            reclaim: BTreeMap::new(),
            outside_reclaim: BTreeMap::new(),
            launch_tier: "haiku".to_owned(),
            program: "claude".to_owned(),
            listener: Some("https://hub.example:8444".to_owned()),
            delegates: std::collections::BTreeMap::default(),
            codex: None,
        }),
    }
    .publish(&conn)
    .unwrap();
    conn
}

/// Files a ticket whose body names `file`, expecting one core.
fn ticket(conn: &mut Connection, title: &str, labels: &[&str], file_named: &str) -> TicketId {
    let id = file(conn, &[(title, labels, &[])]).remove(0);
    conn.execute(
        "UPDATE tickets SET cores = 1, body = ?2 WHERE id = ?1",
        rusqlite::params![id.as_str(), format!("Edit `{file_named}`.")],
    )
    .unwrap();
    id
}

fn set_cloud(conn: &mut Connection, enabled: bool, max_sessions: u32) {
    set_cloud_policy(conn, enabled, max_sessions, 0);
}

fn set_cloud_policy(conn: &mut Connection, enabled: bool, max_sessions: u32, codex_sessions: u32) {
    let mut settings = hub::fleet_settings::settings(conn).unwrap();
    let version = settings.version;
    settings.cloud = Some(CloudPolicy {
        enabled,
        max_sessions,
        codex_sessions,
    });
    hub::fleet_settings::put(conn, version, settings, "operator", start()).unwrap();
}

/// An explained ask from `machine`, or from the launcher on the cloud's behalf. Each ask names
/// a worker of its own, because a worker that already holds a reservation is given it again.
fn ask(conn: &mut Connection, machine: &str, cloud: bool, now: Timestamp) -> Value {
    let session = format!("local_{}", now.seconds_since(start()));
    let mut body = free(machine, &[session.as_str()]);
    body["explain"] = json!(true);
    body["cloud"] = json!(cloud);
    let (status, reply) = post(conn, "/next", &body, now);
    assert_eq!(status, 200, "{reply}");
    reply
}

fn refusal(reply: &Value) -> &str {
    reply["nothing"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a refusal, got {reply}"))
}

#[test]
fn a_cloud_ask_is_refused_when_off_at_the_cap_and_for_a_regression_it_cannot_run() {
    let mut conn = hub_with_cloud();
    let mac = ticket(&mut conn, "mac work", &[], "client/src/view.rs");

    // Off by default.
    let reply = ask(&mut conn, "m-1", true, start());
    assert_eq!(refusal(&reply), "the cloud is off");
    // On with a cap of zero starts nothing, and says so.
    set_cloud(&mut conn, true, 0);
    let reply = ask(&mut conn, "m-1", true, at(1.0));
    assert_eq!(
        refusal(&reply),
        "the cloud's cap is 0 sessions, so none start"
    );

    // On with a cap of one, the cloud takes the ticket whose files feed a macOS-only family:
    // its landing leaves that family to tip verification.
    set_cloud(&mut conn, true, 1);
    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert_eq!(reply["ticket"], mac.as_str(), "{reply}");
    assert_eq!(reply["machine"], "cloud");
    let status = super::cloud_status(&conn, at(3.0)).unwrap().unwrap();
    assert_eq!(status.sessions.len(), 1);
    assert_eq!(status.sessions[0].ticket, mac);
    assert_eq!(status.sessions[0].session, None);

    // The reservation is open, so the cap is reached.
    let reply = ask(&mut conn, "m-1", true, at(3.0));
    assert_eq!(
        refusal(&reply),
        "the cloud is at its cap: 1 of 1 sessions open"
    );
    let status = super::cloud_status(&conn, at(4.0)).unwrap().unwrap();
    assert_eq!(
        status.refusal.map(|(_, reason)| reason).as_deref(),
        Some("the cloud is at its cap: 1 of 1 sessions open")
    );

    // Under a higher cap, a regression in the family the cloud skips is refused: it must run
    // that family. A fleet machine, which runs it, takes it.
    let bench = ticket(&mut conn, "bench fix", &[], "bench/rollouts.rs");
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('bench:rollouts', ?1, 'b1', 'a1', 'open')",
        [bench.as_str()],
    )
    .unwrap();
    set_cloud(&mut conn, true, 2);
    let reply = ask(&mut conn, "m-1", true, at(4.0));
    assert!(refusal(&reply).contains("check families"), "{reply}");
    let reply = ask(&mut conn, "m-1", false, at(5.0));
    assert_eq!(reply["ticket"], bench.as_str(), "{reply}");

    // A machine other than the launcher may not ask on the cloud's behalf.
    let mut body = free("m-2", &["local_b"]);
    body["cloud"] = json!(true);
    let (status, reply) = post(&mut conn, "/next", &body, at(6.0));
    assert_eq!(status, 403, "{reply}");
}

#[test]
fn a_path_derived_need_keeps_a_ticket_off_the_cloud_and_names_the_need() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 1);
    let hub_work = ticket(&mut conn, "hub work", &[], "ignite/crates/hub/src/a.rs");
    let reply = ask(&mut conn, "m-1", true, start());
    assert!(refusal(&reply).contains("such as fleet"), "{reply}");
    // Every fleet machine offers `fleet`.
    let reply = ask(&mut conn, "m-2", false, at(1.0));
    assert_eq!(reply["ticket"], hub_work.as_str(), "{reply}");
}

#[test]
fn a_machine_that_lacks_a_needed_capability_is_not_offered_the_ticket() {
    let mut conn = hub_with_cloud();
    let gpu = ticket(&mut conn, "render", &["needs:gpu"], "docs/render.md");
    let reply = ask(&mut conn, "m-2", false, start());
    assert!(refusal(&reply).contains("such as gpu"), "{reply}");
    let reply = ask(&mut conn, "m-1", false, at(1.0));
    assert_eq!(reply["ticket"], gpu.as_str(), "{reply}");
}

#[test]
fn an_inherited_need_covers_an_epics_children_and_needs_person_goes_nowhere() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    let (epic, children) = file_under(&mut conn, Parent::Epic(Some(2)), &[("watch", &[], &[])]);
    let epic = epic.unwrap();
    conn.execute(
        "UPDATE tickets SET labels = '[\"needs:arena\"]' WHERE id = ?1",
        [epic.as_str()],
    )
    .unwrap();
    conn.execute(
        "UPDATE tickets SET cores = 1, body = 'Read `docs/arena.md`.' WHERE id = ?1",
        [children[0].as_str()],
    )
    .unwrap();
    // The cloud offers no capability, so it is not offered the child.
    let reply = ask(&mut conn, "m-1", true, start());
    assert!(refusal(&reply).contains("such as arena"), "{reply}");
    let needs = super::ticket_needs(&conn, &children[0]).unwrap();
    assert_eq!(needs[0].capability.as_str(), "arena");
    assert_eq!(
        needs[0].source,
        ignite_core::needs::NeedSource::Inherited {
            ticket: epic.clone()
        }
    );

    // With `needs:person` on the epic instead, no machine takes the child.
    conn.execute(
        "UPDATE tickets SET labels = '[\"needs:person\"]' WHERE id = ?1",
        [epic.as_str()],
    )
    .unwrap();
    for (n, machine) in ["m-1", "m-2"].into_iter().enumerate() {
        let reply = ask(&mut conn, machine, false, at(1.0 + n as f64));
        assert!(refusal(&reply).contains("such as person"), "{reply}");
    }
}

/// A request to one of the launcher's routes from `machine`, with `body` as JSON.
fn launcher_call(
    conn: &mut Connection,
    machine: &str,
    method: &str,
    path: &str,
    body: &Value,
    now: Timestamp,
) -> (u16, Value) {
    let request = super::super::Request {
        method: method.into(),
        path: path.into(),
        query: Vec::new(),
        writer: Some(crate::auth::Writer {
            machine: machine.parse().unwrap(),
            actor: "test".into(),
        }),
        body: serde_json::to_vec(body).unwrap(),
        headers: Vec::new(),
    };
    let response = super::cloud_launch::handle(conn, &request, now).expect("a launcher route");
    let body = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    (response.status, body)
}

#[test]
fn the_launcher_turns_a_cloud_reservation_into_a_code_and_can_give_it_back() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 1);
    let engine = ticket(
        &mut conn,
        "engine work",
        &["tier:light"],
        "engine/src/rules.rs",
    );
    let reservation = ask(&mut conn, "m-1", true, start());
    assert_eq!(reservation["ticket"], engine.as_str(), "{reservation}");
    let request = json!({"ticket": engine, "reservation": reservation["code"]});

    // Only the launcher may ask, and only with the reservation's code.
    let (status, _) = launcher_call(
        &mut conn,
        "m-2",
        "POST",
        "/cloud/launches",
        &request,
        at(1.0),
    );
    assert_eq!(status, 403);
    let wrong = json!({"ticket": engine, "reservation": "other"});
    let (status, _) = launcher_call(&mut conn, "m-1", "POST", "/cloud/launches", &wrong, at(1.0));
    assert_eq!(status, 409);
    let (status, launch) = launcher_call(
        &mut conn,
        "m-1",
        "POST",
        "/cloud/launches",
        &request,
        at(1.0),
    );
    assert_eq!(status, 200, "{launch}");
    assert_eq!(launch["tier"], "light");
    assert_eq!(launch["listener"], "https://hub.example:8444");
    assert!(launch["code"].as_str().unwrap().starts_with("igcc_"));
    assert_eq!(hub::cloud_tokens::open_sessions(&conn, at(2.0)).unwrap(), 1);

    // The launch keeps the reservation live as long as the code, past dispatch's 10 minutes, so
    // neither the code nor the ticket is lost while the session is still starting, and the open
    // session is still dated from its launch.
    hub::cloud_tokens::revoke_unheld(&conn, at(1200.0)).unwrap();
    assert_eq!(
        hub::cloud_tokens::open_sessions(&conn, at(1200.0)).unwrap(),
        1
    );
    let status = super::cloud_status(&conn, at(1200.0)).unwrap().unwrap();
    assert_eq!(status.sessions.len(), 1, "{:?}", status.sessions);
    assert_eq!(status.sessions[0].since, at(1.0), "{:?}", status.sessions);

    // Giving it back before any session claims it drops the reservation and ends the code.
    let release = json!({"ticket": engine, "reason": "the launch turn named no session"});
    let path = "/cloud/sessions/release";
    let (status, reply) = launcher_call(&mut conn, "m-1", "POST", path, &release, at(3.0));
    assert_eq!((status, &reply), (200, &json!({"released": true})));
    let (_, reply) = launcher_call(&mut conn, "m-1", "POST", path, &release, at(4.0));
    assert_eq!(reply, json!({"released": false}));
    hub::cloud_tokens::revoke_unheld(&conn, at(5.0)).unwrap();
    assert_eq!(hub::cloud_tokens::open_sessions(&conn, at(5.0)).unwrap(), 0);
    let status = super::cloud_status(&conn, at(5.0)).unwrap().unwrap();
    assert!(status.sessions.is_empty(), "{:?}", status.sessions);
}

#[test]
fn the_launcher_takes_back_a_ticket_its_session_claimed() {
    let mut conn = hub_with_cloud();
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/rules.rs");
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    conn.execute(
        "UPDATE tickets SET status = 'in_progress', assignee = 'cloud-worker',
                session = 'cloud-worker', machine = ?2, claimed_at = ?3 WHERE id = ?1",
        rusqlite::params![
            engine.as_str(),
            format!("cloud-{session}"),
            start().to_string()
        ],
    )
    .unwrap();
    let release = json!({"ticket": engine, "session": session, "reason": "stalled"});
    let path = "/cloud/sessions/release";
    let (status, reply) = launcher_call(&mut conn, "m-1", "POST", path, &release, at(1.0));
    assert_eq!(
        (status, &reply),
        (200, &json!({"released": true})),
        "{reply}"
    );
    let (status, assignee, machine): (String, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT status, assignee, machine FROM tickets WHERE id = ?1",
            [engine.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!((status.as_str(), assignee, machine), ("open", None, None));
}

#[test]
fn a_tiers_routine_is_stored_for_the_launcher_alone() {
    let mut conn = hub_with_cloud();
    let path = "/cloud/routines/light";
    let (status, _) = launcher_call(&mut conn, "m-1", "GET", path, &Value::Null, start());
    assert_eq!(status, 404);
    let routine = json!({"id": "trig_01VgtdeaJ6BUA5cHB6B1SCN5", "created_at": start()});
    let (status, _) = launcher_call(&mut conn, "m-2", "PUT", path, &routine, start());
    assert_eq!(status, 403);
    let (status, _) = launcher_call(&mut conn, "m-1", "PUT", path, &routine, start());
    assert_eq!(status, 200);
    let (status, stored) = launcher_call(&mut conn, "m-1", "GET", path, &Value::Null, at(1.0));
    assert_eq!((status, stored), (200, routine));
    let stored = hub::cloud_tokens::routine(&conn, "light").unwrap().unwrap();
    assert_eq!(stored.id, "trig_01VgtdeaJ6BUA5cHB6B1SCN5");
}

/// `ignite fleet cloud launch <ticket>`'s request from `actor`.
fn manual_launch(
    conn: &mut Connection,
    actor: &str,
    ticket: &TicketId,
    now: Timestamp,
) -> (u16, Value) {
    let request = super::super::Request {
        method: "POST".into(),
        path: "/fleet/cloud/launch".into(),
        query: Vec::new(),
        writer: Some(crate::auth::Writer {
            machine: "m-2".parse().unwrap(),
            actor: actor.into(),
        }),
        body: serde_json::to_vec(&json!({ "ticket": ticket })).unwrap(),
        headers: Vec::new(),
    };
    let response = super::cloud_manual::handle(conn, &request, now).expect("the manual route");
    let body = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    (response.status, body)
}

fn change_log(conn: &Connection) -> Vec<String> {
    hub::fleet_settings::changes(conn, 20)
        .unwrap()
        .into_iter()
        .map(|change| format!("{}: {}", change.actor, change.summary))
        .collect()
}

#[test]
fn a_manual_launch_reaches_the_launcher_while_the_cloud_is_off() {
    let mut conn = hub_with_cloud();
    let engine = ticket(
        &mut conn,
        "engine work",
        &["tier:light"],
        "engine/src/rules.rs",
    );
    let other = ticket(&mut conn, "more engine work", &[], "engine/src/zones.rs");

    let (status, reply) = manual_launch(&mut conn, "thurn", &engine, start());
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["ticket"], engine.as_str());
    assert_eq!(
        change_log(&conn)[0],
        format!("thurn: cloud launch {engine}")
    );

    // The cloud is off, yet the launcher is given the manual reservation and mints its code.
    let reservation = ask(&mut conn, "m-1", true, at(15.0));
    assert_eq!(reservation["ticket"], engine.as_str(), "{reservation}");
    assert_eq!(reservation["machine"], "cloud");
    let request = json!({"ticket": engine, "reservation": reservation["code"]});
    let (status, launch) = launcher_call(
        &mut conn,
        "m-1",
        "POST",
        "/cloud/launches",
        &request,
        at(16.0),
    );
    assert_eq!(status, 200, "{launch}");
    assert_eq!(launch["tier"], "light");
    assert!(launch["code"].as_str().unwrap().starts_with("igcc_"));

    // Once launched it is not given out again, and ordinary cloud dispatch is still off.
    let reply = ask(&mut conn, "m-1", true, at(30.0));
    assert_eq!(refusal(&reply), "the cloud is off");
    let status = super::cloud_status(&conn, at(31.0)).unwrap().unwrap();
    assert_eq!(status.sessions.len(), 1);
    // A launched session is dated from its launch, since the launch moves the reservation's
    // expiry to its code's.
    assert_eq!(
        (&status.sessions[0].ticket, status.sessions[0].since),
        (&engine, at(16.0))
    );

    // When the cloud is at its cap, a manual launch waits behind the cap, names the session
    // holding the cap and its queue position, and starts once the open session ends.
    set_cloud(&mut conn, true, 1);
    let (status, reply) = manual_launch(&mut conn, "ignite", &other, at(40.0));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["waiting"]["position"], 1);
    assert_eq!(reply["waiting"]["holding"][0]["ticket"], engine.as_str());
    let held = ask(&mut conn, "m-1", true, at(41.0));
    assert_eq!(
        refusal(&held),
        "the cloud is at its cap: 1 of 1 sessions open"
    );
    let status = super::cloud_status(&conn, at(42.0)).unwrap().unwrap();
    assert_eq!(status.sessions.len(), 1);
    assert_eq!(status.waiting.len(), 1);
    assert_eq!(status.waiting[0].ticket, other);

    // Unclaimed, each lapses after 30 minutes, and the change log says so. The launched one
    // lapses 30 minutes after its launch, when its code expires, freeing the cap for `other`.
    hub::fleet::lapse(&conn, at(1815.0)).unwrap();
    assert_eq!(
        super::cloud_status(&conn, at(1815.0))
            .unwrap()
            .unwrap()
            .sessions
            .len(),
        1
    );
    hub::fleet::lapse(&conn, at(1816.0)).unwrap();
    assert_eq!(
        change_log(&conn)[0],
        format!("ignite: cloud launch {engine} lapsed unclaimed")
    );
    hub::fleet::lapse(&conn, at(1840.0)).unwrap();
    assert_eq!(
        change_log(&conn)[0],
        format!("ignite: cloud launch {other} lapsed unclaimed")
    );
}

#[test]
fn a_manual_launch_is_refused_with_the_reason_for_a_ticket_dispatch_would_not_send() {
    let mut conn = hub_with_cloud();
    let bench = ticket(
        &mut conn,
        "measure",
        &["needs:bench"],
        "engine/src/rules.rs",
    );
    let mac = ticket(&mut conn, "mac fix", &[], "client/src/view.rs");
    let claimed = ticket(&mut conn, "taken", &[], "engine/src/a.rs");
    conn.execute(
        "UPDATE tickets SET status = 'in_progress', assignee = 'local_w', session = 'local_w',
                machine = 'm-2', claimed_at = ?2 WHERE id = ?1",
        rusqlite::params![claimed.as_str(), start().to_string()],
    )
    .unwrap();
    let free = ticket(&mut conn, "free", &[], "engine/src/b.rs");

    let refused = |conn: &mut Connection, actor: &str, ticket: &TicketId, n: f64| {
        let (status, reply) = manual_launch(conn, actor, ticket, at(n));
        (
            status,
            reply["error"].as_str().unwrap_or_default().to_owned(),
        )
    };
    let (status, reason) = refused(&mut conn, "thurn", &bench, 1.0);
    assert_eq!(status, 409);
    assert_eq!(
        reason,
        format!("{bench} needs bench, which [pool.cloud] does not offer")
    );
    // A regression ticket must run the family that regressed, which the cloud cannot.
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('mac:view', ?1, 'b1', 'a1', 'open')",
        [mac.as_str()],
    )
    .unwrap();
    let (status, reason) = refused(&mut conn, "thurn", &mac, 2.0);
    assert_eq!(status, 409);
    assert_eq!(
        reason,
        format!("{mac} is a regression in check families the cloud cannot run on Linux: mac")
    );
    let (status, reason) = refused(&mut conn, "thurn", &claimed, 3.0);
    assert_eq!(status, 409);
    assert_eq!(reason, format!("{claimed} is claimed by local_w"));

    // A worker holding an ordinary ticket is not the operator.
    let (status, reason) = refused(&mut conn, "local_w", &free, 4.0);
    assert_eq!(status, 403);
    assert!(reason.contains("only the operator"), "{reason}");
    // A graph-repair worker may, as a justiciar does.
    conn.execute(
        "UPDATE tickets SET labels = '[\"graph-repair\"]' WHERE id = ?1",
        [claimed.as_str()],
    )
    .unwrap();
    assert_eq!(manual_launch(&mut conn, "local_w", &free, at(5.0)).0, 200);
    // A ticket reserved already is refused.
    let (status, reason) = refused(&mut conn, "thurn", &free, 6.0);
    assert_eq!(status, 409);
    assert_eq!(reason, format!("{free} is already reserved for cloud"));
    let launches: Vec<String> = change_log(&conn)
        .into_iter()
        .filter(|change| change.contains("cloud launch"))
        .collect();
    assert_eq!(launches, [format!("local_w: cloud launch {free}")]);
}

#[test]
fn a_vizier_round_may_launch_a_ticket_in_the_cloud_while_an_ordinary_worker_may_not() {
    let mut conn = hub_with_cloud();
    let held = ticket(&mut conn, "held", &[], "engine/src/a.rs");
    conn.execute(
        "UPDATE tickets SET status = 'in_progress', assignee = 'local_v', session = 'local_v',
                machine = 'm-2', claimed_at = ?2 WHERE id = ?1",
        rusqlite::params![held.as_str(), start().to_string()],
    )
    .unwrap();
    let target = ticket(&mut conn, "target", &[], "engine/src/b.rs");

    let (status, reply) = manual_launch(&mut conn, "local_v", &target, at(1.0));
    assert_eq!(status, 403, "{reply}");
    assert!(
        reply["error"]
            .as_str()
            .unwrap_or_default()
            .contains("holds an ordinary ticket"),
        "{reply}"
    );

    conn.execute(
        "UPDATE tickets SET labels = '[\"vizier\"]' WHERE id = ?1",
        [held.as_str()],
    )
    .unwrap();
    let (status, reply) = manual_launch(&mut conn, "local_v", &target, at(2.0));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["ticket"], target.as_str());
}

/// A ticket whose files feed a family the container does not run, because its `platforms` leave
/// Linux out or `[pool.cloud] skips` names it, goes to the cloud: its landing leaves that family
/// to tip verification.
#[test]
fn families_the_cloud_does_not_run_do_not_keep_a_ticket_off_it() {
    let mut conn = hub_with_cloud();
    let mac = ticket(&mut conn, "mac work", &[], "client/src/view.rs");
    let skipped = ticket(&mut conn, "timing", &[], "bench/src/run.rs");
    for (n, id) in [mac, skipped].iter().enumerate() {
        let (status, reply) = manual_launch(&mut conn, "thurn", id, at(n as f64));
        assert_eq!(status, 200, "{id}: {reply}");
    }
}

/// The native thread a Codex launch prewarmed, and another one.
const THREAD: &str = "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
const OTHER_THREAD: &str = "0199a1b2-c3d4-7e5f-8a9b-ffffffffffff";

/// Gives the cloud a Codex driver for `client`.
fn add_codex(conn: &mut Connection, client: &str) {
    let mut routing = Routing::load(conn).unwrap();
    if let Some(cloud) = routing.cloud.as_mut() {
        cloud.codex = Some(ignite_core::config::CodexDriver {
            environment: "asenvcfg_saved".to_owned(),
            program: "ignite-codex-cloud".to_owned(),
            client: client.to_owned(),
            worker_env: None,
            worker_setup: None,
        });
    }
    routing.publish(conn).unwrap();
    // Automatic Codex dispatch needs the provider to take new work; tests of the refusals set
    // the switch and share themselves with `set_codex`.
    set_codex(conn, true, 1);
}

/// Sets the codex provider's switch and share, leaving the rest of the fleet settings alone.
fn set_codex(conn: &mut Connection, enabled: bool, share: u32) {
    let mut settings = hub::fleet_settings::settings(conn).unwrap();
    let version = settings.version;
    let setting = settings.providers.entry("codex".to_owned()).or_default();
    setting.enabled = enabled;
    setting.share = share;
    hub::fleet_settings::put(conn, version, settings, "operator", start()).unwrap();
}

/// An ask from the launcher whose room offers `providers`.
fn ask_offering(conn: &mut Connection, providers: &[&str], now: Timestamp) -> Value {
    let mut body = free("m-1", &[&format!("local_{}", now.seconds_since(start()))]);
    body["explain"] = json!(true);
    body["cloud"] = json!(true);
    let offers: Vec<Value> = providers
        .iter()
        .map(|name| json!({"name": name, "tiers": ["light"]}))
        .collect();
    body["room"] = json!({"start": 1, "providers": offers, "memory_pressed": false});
    let (status, reply) = post(conn, "/next", &body, now);
    assert_eq!(status, 200, "{reply}");
    reply
}

/// A request from the launcher to any of its private cloud routes, `POST /cloud/sessions`
/// among them.
fn private_call(conn: &mut Connection, path: &str, body: &Value, now: Timestamp) -> (u16, Value) {
    let request = super::super::Request {
        method: "POST".into(),
        path: path.into(),
        query: Vec::new(),
        writer: Some(crate::auth::Writer {
            machine: "m-1".parse().unwrap(),
            actor: "test".into(),
        }),
        body: serde_json::to_vec(body).unwrap(),
        headers: Vec::new(),
    };
    let response = crate::routes::cloud::handle_private(conn, &request, now).expect("a route");
    let body = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    (response.status, body)
}

fn codes(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM cloud_tokens WHERE scope = 'code'",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

/// A Codex manual launch is unavailable without a driver this Ignite can run; with one, only a
/// launcher that offers Codex is given it, only a Codex launch naming a thread mints its code,
/// and only that thread is registered, under its own UUID.
#[test]
fn a_codex_launch_is_given_minted_and_registered_only_for_codex_and_its_thread() {
    let mut conn = hub_with_cloud();
    let engine = ticket(
        &mut conn,
        "engine work",
        &["provider:codex"],
        "engine/src/rules.rs",
    );
    let (status, reply) = manual_launch(&mut conn, "local_w", &engine, start());
    assert_eq!(status, 409);
    assert_eq!(
        reply["error"],
        format!("{engine} is pinned to provider codex")
    );
    let launch = |conn: &mut Connection, now| {
        let body = json!({"ticket": engine, "provider": "codex"});
        private_call(conn, "/fleet/cloud/launch", &body, now)
    };
    let (status, reply) = launch(&mut conn, start());
    assert_eq!(status, 503, "{reply}");
    add_codex(&mut conn, "0.172.0");
    let (status, reply) = launch(&mut conn, at(1.0));
    assert_eq!(status, 503, "{reply}");
    assert!(
        reply["error"].as_str().unwrap().contains("0.172.0"),
        "{reply}"
    );
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    let (status, reply) = launch(&mut conn, at(2.0));
    assert_eq!(
        (status, &reply["provider"]),
        (200, &json!("codex")),
        "{reply}"
    );
    assert_eq!(
        change_log(&conn)[0],
        format!("test: cloud launch {engine} on codex")
    );

    // A launcher that offers only Claude, or asks without room, is not given it.
    assert_eq!(
        refusal(&ask(&mut conn, "m-1", true, at(3.0))),
        "the cloud is off"
    );
    let reply = ask_offering(&mut conn, &["claude"], at(4.0));
    assert_eq!(refusal(&reply), "the cloud is off");
    let reservation = ask_offering(&mut conn, &["claude", "codex"], at(5.0));
    assert_eq!(reservation["ticket"], engine.as_str(), "{reservation}");
    assert_eq!(reservation["provider"], "codex");

    // A Claude launch with or without a thread, and a Codex launch naming no thread or a Claude
    // session, all mint nothing.
    let code = &reservation["code"];
    for (provider, session) in [
        (None, None),
        (Some("claude"), Some(THREAD)),
        (Some("codex"), None),
        (Some("codex"), Some("cse_0123456789abcdefghijKLMN")),
    ] {
        let mut request = json!({"ticket": engine, "reservation": code});
        if let Some(provider) = provider {
            request["provider"] = json!(provider);
        }
        if let Some(session) = session {
            request["session"] = json!(session);
        }
        let (status, reply) = private_call(&mut conn, "/cloud/launches", &request, at(6.0));
        assert_eq!(status, 409, "{provider:?} {session:?}: {reply}");
    }
    assert_eq!(codes(&conn), 0);
    let request = json!({"ticket": engine, "reservation": code,
                         "provider": "codex", "session": THREAD});
    let (status, minted) = private_call(&mut conn, "/cloud/launches", &request, at(7.0));
    assert_eq!(status, 200, "{minted}");
    assert_eq!(minted["provider"], "codex");
    assert!(minted["code"].as_str().unwrap().starts_with("igcc_"));

    // Neither a Claude session nor another thread is registered on its code.
    let register = |session: &str| {
        json!({"ticket": engine, "session": session, "tier": "default",
               "routine": "asenvcfg_saved", "started_at": at(8.0)})
    };
    for session in ["cse_0123456789abcdefghijKLMN", OTHER_THREAD] {
        let (status, reply) =
            private_call(&mut conn, "/cloud/sessions", &register(session), at(8.0));
        assert_eq!(status, 409, "{session}: {reply}");
    }
    let (status, reply) = private_call(&mut conn, "/cloud/sessions", &register(THREAD), at(8.0));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply, json!({"session": THREAD, "accepted": true}));
}

/// Ordinary dispatch for the cloud stays Claude's when the launcher offers Codex too, and a
/// Codex launch of its reservation mints no code.
#[test]
fn ordinary_cloud_dispatch_stays_claudes_when_the_launcher_offers_codex() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud(&mut conn, true, 1);
    let engine = ticket(
        &mut conn,
        "engine work",
        &["tier:light"],
        "engine/src/rules.rs",
    );
    // Offered Codex alone, ordinary dispatch starts nothing rather than a Codex session.
    let reply = ask_offering(&mut conn, &["codex"], start());
    assert!(reply["ticket"].is_null(), "{reply}");
    let reservation = ask_offering(&mut conn, &["codex", "claude"], at(0.5));
    assert_eq!(reservation["ticket"], engine.as_str(), "{reservation}");
    assert_eq!(reservation["provider"], "claude");
    // A Codex launch of the Claude reservation mints nothing.
    let request = json!({"ticket": engine, "reservation": reservation["code"],
                         "provider": "codex", "session": THREAD});
    let (status, reply) = private_call(&mut conn, "/cloud/launches", &request, at(1.0));
    assert_eq!(status, 409, "{reply}");
    // Nor does a Claude launch of it that names a Codex thread.
    let request = json!({"ticket": engine, "reservation": reservation["code"],
                         "session": THREAD});
    let (status, reply) = private_call(&mut conn, "/cloud/launches", &request, at(2.0));
    assert_eq!(status, 409, "{reply}");
    assert!(
        reply["error"]
            .as_str()
            .unwrap()
            .contains("is a Codex thread"),
        "{reply}"
    );
    assert_eq!(codes(&conn), 0);
}

#[path = "dispatch_cloud_tests/codex.rs"]
mod codex;
#[path = "dispatch_cloud_tests/freeze.rs"]
mod freeze;
#[path = "dispatch_cloud_tests/gate_platforms.rs"]
mod gate_platforms;
#[path = "dispatch_cloud_tests/give_back.rs"]
mod give_back;
#[path = "dispatch_cloud_tests/hub_commands.rs"]
mod hub_commands;
#[path = "dispatch_cloud_tests/paused.rs"]
mod paused;
#[path = "dispatch_cloud_tests/recovery.rs"]
mod recovery;
#[path = "dispatch_cloud_tests/refused.rs"]
mod refused;
