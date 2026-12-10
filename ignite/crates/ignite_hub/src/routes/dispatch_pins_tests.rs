//! Dispatch and release honor independently inherited machine and provider pins.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::config::Os;
use ignite_core::fleet::MachineState;
use ignite_core::protocol::tickets::BatchRequest;
use ignite_store::hub::{self, batch, tickets};

use super::tests::{
    at, claim, claim_reserved, file, free, landed, open, post, register, release, start,
};

fn two_machines() -> Connection {
    let mut conn = open();
    register(&mut conn);
    let second = json!({"machine": "m-2", "name": "cygnus", "os": "windows",
                        "cores": 8, "memory_mb": 16384, "families": [], "version": "v"});
    assert_eq!(
        post(&mut conn, "/machines/register", &second, start()).0,
        200
    );
    conn
}

fn set(conn: &Connection, id: &str, column: &str, value: impl rusqlite::ToSql) {
    let sql = format!("UPDATE tickets SET {column} = ?2 WHERE id = ?1");
    conn.execute(&sql, rusqlite::params![id, value]).unwrap();
}

/// A machine's idle workers, all of `app`.
fn free_app(sessions: &[&str], app: &str) -> Value {
    let mut body = free("m-1", sessions);
    for worker in body["idle_workers"].as_array_mut().unwrap() {
        worker["app"] = json!(app);
    }
    body
}

#[test]
fn provider_and_machine_pins_filter_workers() {
    let mut conn = two_machines();
    let ids = file(
        &mut conn,
        &[
            ("on cygnus", &[], &[]),
            ("codex", &[], &[]),
            ("unpinned", &[], &[]),
        ],
    );
    set(&conn, ids[0].as_str(), "labels", r#"["machine:cygnus"]"#);
    set(&conn, ids[1].as_str(), "labels", r#"["provider:codex"]"#);
    // jarvis's Claude worker gets only the unpinned ticket.
    let (_, first) = post(&mut conn, "/next", &free("m-1", &["local_a"]), start());
    assert_eq!(first["ticket"], ids[2].as_str());
    let (_, none) = post(&mut conn, "/next", &free("m-1", &["local_b"]), at(1.0));
    assert_eq!(none, Value::Null);
    // jarvis's Codex worker gets the ticket pinned to its provider.
    let (_, codex) = post(
        &mut conn,
        "/next",
        &free_app(&["local_x"], "codex"),
        at(2.0),
    );
    assert_eq!(codex["ticket"], ids[1].as_str());
}

#[test]
fn whichever_machine_asks_first_can_take_an_unpinned_ticket() {
    for machine in ["m-1", "m-2"] {
        let mut conn = two_machines();
        let id = file(&mut conn, &[("unpinned", &[], &[])]).remove(0);
        let mut asking = free(machine, &["local_a"]);
        if machine == "m-2" {
            asking["os"] = json!("windows");
        }
        let (_, offer) = post(&mut conn, "/next", &asking, start());
        assert_eq!(offer["ticket"], id.as_str());
    }
}

#[test]
fn an_os_requirement_set_on_create_or_update_filters_dispatch() {
    for set_on_create in [true, false] {
        let mut conn = two_machines();
        let mut fields = json!({"title": "Native work", "priority": 0});
        if set_on_create {
            fields["needs_os"] = json!("macos");
        }
        let filed: BatchRequest = serde_json::from_value(json!({"ops": [
            {"op": "create", "fields": fields},
            {"op": "create", "fields": {"title": "Portable work", "priority": 1}},
        ]}))
        .unwrap();
        let batch::BatchOutcome::Applied(reply) =
            batch::apply(&mut conn, &filed, "planner", "m-1", start()).unwrap()
        else {
            panic!("filing conflicted");
        };
        let native = reply.results[0].id.as_str();
        let portable = reply.results[1].id.as_str();
        if !set_on_create {
            let updated: BatchRequest = serde_json::from_value(json!({"ops": [
                {"op": "update", "id": native, "set": {"needs_os": "macos"}},
            ]}))
            .unwrap();
            assert!(matches!(
                batch::apply(&mut conn, &updated, "planner", "m-1", at(1.0)).unwrap(),
                batch::BatchOutcome::Applied(_)
            ));
        }
        let ticket = tickets::load(&conn, native).unwrap().unwrap();
        assert_eq!(ticket.needs_os, Some(Os::Macos));

        let mut windows = free("m-2", &["local_windows"]);
        windows["os"] = json!("windows");
        let (status, offer) = post(&mut conn, "/next", &windows, at(2.0));
        assert_eq!(status, 200, "{offer}");
        assert_eq!(offer["ticket"], portable);
        windows["idle_workers"][0]["session"] = json!("local_windows_2");
        let (status, offer) = post(&mut conn, "/next", &windows, at(3.0));
        assert_eq!(status, 200, "{offer}");
        assert_eq!(offer, Value::Null);

        let (status, offer) = post(&mut conn, "/next", &free("m-1", &["local_mac"]), at(4.0));
        assert_eq!(status, 200, "{offer}");
        assert_eq!(offer["ticket"], native);
    }
}

#[test]
fn batch_filing_honors_legacy_os_labels_and_explicit_requirements() {
    let mut conn = two_machines();
    let request = super::Request {
        method: "POST".into(),
        path: "/batch".into(),
        query: Vec::new(),
        writer: Some(crate::auth::Writer {
            machine: "m-1".parse().unwrap(),
            actor: "planner".into(),
        }),
        body: serde_json::to_vec(&json!({"ops": [
            {"op": "create", "fields": {"title": "macOS work", "labels": ["needs:macos"]}},
            {"op": "create", "fields": {"title": "Windows work", "labels": ["needs:macos"],
                                        "needs_os": "windows"}},
            {"op": "update", "id": "$1", "add_labels": ["needs:macos", "tier:sonnet"]},
        ]}))
        .unwrap(),
        headers: Vec::new(),
    };
    let response = crate::routes::tickets::handle(&mut conn, &request, start()).unwrap();
    let reply: Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(response.status, 200, "{reply}");
    let macos = reply["results"][0]["id"].as_str().unwrap();
    let windows = reply["results"][1]["id"].as_str().unwrap();
    let ticket = tickets::load(&conn, macos).unwrap().unwrap();
    assert_eq!(ticket.needs_os, Some(Os::Macos));
    assert!(ticket.labels.is_empty());
    let ticket = tickets::load(&conn, windows).unwrap().unwrap();
    assert_eq!(ticket.needs_os, Some(Os::Windows));
    assert_eq!(ticket.labels, ["tier:sonnet"]);

    let mut request = free("m-2", &["local_windows"]);
    request["os"] = json!("windows");
    let (status, offer) = post(&mut conn, "/next", &request, at(1.0));
    assert_eq!(status, 200, "{offer}");
    assert_eq!(offer["ticket"], windows);
    request["idle_workers"][0]["session"] = json!("local_windows_2");
    let (status, offer) = post(&mut conn, "/next", &request, at(2.0));
    assert_eq!(status, 200, "{offer}");
    assert_eq!(offer, Value::Null);

    let (status, offer) = post(&mut conn, "/next", &free("m-1", &["local_mac"]), at(3.0));
    assert_eq!(status, 200, "{offer}");
    assert_eq!(offer["ticket"], macos);
}

#[test]
fn an_epics_machine_pin_applies_to_its_children() {
    let mut conn = two_machines();
    let id = file(&mut conn, &[("child", &[], &[])]).remove(0);
    let child = tickets::load(&conn, id.as_str()).unwrap().unwrap();
    let epic = child.parent.unwrap();
    set(&conn, epic.as_str(), "labels", r#"["machine:cygnus"]"#);
    let (_, none) = post(&mut conn, "/next", &free("m-1", &["local_a"]), start());
    assert_eq!(none, Value::Null);
    let mut windows = free("m-2", &["local_b"]);
    windows["os"] = json!("windows");
    let (_, offer) = post(&mut conn, "/next", &windows, at(1.0));
    assert_eq!(offer["ticket"], id.as_str());
}

#[test]
fn a_ticket_holding_master_falls_back_when_its_machine_is_silent() {
    let mut conn = two_machines();
    let ids = file(&mut conn, &[("fault on cygnus", &[], &[])]);
    let id = ids[0].as_str();
    set(
        &conn,
        id,
        "labels",
        r#"["justiciar","machine:cygnus","provider:claude"]"#,
    );
    set(&conn, id, "fallback", 1);
    let (_, early) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(1799.0));
    assert_eq!(early, Value::Null);
    let (_, wrong_provider) = post(
        &mut conn,
        "/next",
        &free_app(&["local_x"], "codex"),
        at(1800.0),
    );
    assert_eq!(wrong_provider, Value::Null);
    let (_, taken) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(1800.0));
    assert_eq!(taken["ticket"], id);
    // Released again and needing Windows, it has nowhere else to go.
    post(
        &mut conn,
        "/claims",
        &claim_reserved(&taken, "local_a"),
        at(1801.0),
    );
    post(&mut conn, "/release", &release(id, "local_a"), at(1802.0));
    set(&conn, id, "needs_os", "windows");
    let (_, none) = post(&mut conn, "/next", &free("m-1", &["local_b"]), at(1803.0));
    assert_eq!(none, Value::Null);
}

/// Releases `id`, claimed on jarvis, with a saved branch on which a landing gate has run, so its
/// saved work is finished.
fn finished_on_jarvis(conn: &mut Connection, id: &str, now: f64) {
    let (status, reply) = post(conn, "/claims", &claim(id, "local_w"), at(now));
    assert_eq!(status, 200, "{reply}");
    conn.execute(
        "INSERT INTO records (ticket, session, at, verb, machine, class, queued_s, wall_s, cpu_s,
                              peak_mb, outcome, ignite)
         VALUES (?1, 'local_w', ?2, 'land', 'm-1', 'land', 0, 1, 1, 0, 'fail', 'test')",
        rusqlite::params![id, at(now).to_string()],
    )
    .unwrap();
    let mut body = release(id, "local_w");
    body["branch"] = json!(format!("refs/ignite/tickets/{id}"));
    assert_eq!(post(conn, "/release", &body, at(now + 1.0)).0, 200);
}

/// A machine pin binds where work runs, not where finished work lands: once a landing gate has
/// run on the saved branch, the pin yields when its machine has been silent for half an hour.
#[test]
fn finished_work_leaves_a_silent_pinned_machine() {
    let mut conn = two_machines();
    let ids = file(
        &mut conn,
        &[("finished", &[], &[]), ("not started", &[], &[])],
    );
    finished_on_jarvis(&mut conn, ids[0].as_str(), 1.0);
    for id in &ids {
        set(&conn, id.as_str(), "labels", r#"["machine:cygnus"]"#);
    }
    // cygnus registered at the start, so for half an hour it counts as heard from.
    let (_, early) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(1799.0));
    assert_eq!(early, Value::Null);
    let (_, taken) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(1800.0));
    assert_eq!(taken["ticket"], ids[0].as_str());
    // Work that has not been finished still waits for its machine.
    let (_, none) = post(&mut conn, "/next", &free("m-1", &["local_b"]), at(1801.0));
    assert_eq!(none, Value::Null);
}

/// The pin also yields at once when its machine reports but cannot land the work: it is
/// `checks-only`, or less than half as fast as the fastest machine that can.
#[test]
fn finished_work_leaves_a_pinned_machine_that_cannot_land_it() {
    for (state, speed) in [
        (MachineState::ChecksOnly, "1.0"),
        (MachineState::Active, "0.4"),
    ] {
        let mut conn = two_machines();
        let id = file(&mut conn, &[("finished", &[], &[])]).remove(0);
        finished_on_jarvis(&mut conn, id.as_str(), 1.0);
        set(&conn, id.as_str(), "labels", r#"["machine:cygnus"]"#);
        let mut settings = hub::fleet_settings::settings(&conn).unwrap();
        let version = settings.version;
        let cygnus = settings.machines.entry("cygnus".to_owned()).or_default();
        cygnus.state = state;
        cygnus.speed = Some(speed.parse().unwrap());
        hub::fleet_settings::put(&mut conn, version, settings, "operator", at(2.0)).unwrap();
        let (_, taken) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(3.0));
        assert_eq!(taken["ticket"], id.as_str(), "{state} at speed {speed}");
    }
}

/// An active pinned machine at least half as fast as the fastest keeps its finished work.
#[test]
fn finished_work_stays_with_a_pinned_machine_that_can_land_it() {
    let mut conn = two_machines();
    let id = file(&mut conn, &[("finished", &[], &[])]).remove(0);
    finished_on_jarvis(&mut conn, id.as_str(), 1.0);
    set(&conn, id.as_str(), "labels", r#"["machine:cygnus"]"#);
    let (_, none) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(3.0));
    assert_eq!(none, Value::Null);
}

/// `machine:cloud` is never in the physical `landers` or `heard` sets, so finished work and
/// fallback tickets pinned to the cloud are never handed to a physical machine.
#[test]
fn finished_and_fallback_work_keep_their_cloud_machine_pin() {
    let mut conn = two_machines();
    let ids = file(
        &mut conn,
        &[("finished cloud", &[], &[]), ("fallback cloud", &[], &[])],
    );
    finished_on_jarvis(&mut conn, ids[0].as_str(), 1.0);
    set(
        &conn,
        ids[0].as_str(),
        "labels",
        r#"["machine:cloud","provider:codex"]"#,
    );
    set(&conn, ids[1].as_str(), "labels", r#"["machine:cloud"]"#);
    set(&conn, ids[1].as_str(), "fallback", 1);
    let (_, none) = post(
        &mut conn,
        "/next",
        &free_app(&["local_a"], "codex"),
        at(3.0),
    );
    assert_eq!(none, Value::Null);
    let (_, none) = post(&mut conn, "/next", &free("m-1", &["local_b"]), at(1800.0));
    assert_eq!(none, Value::Null);
}

/// Seen on the fleet: a regression pinned to the culprit's machine waited there while that
/// machine kept reporting with every slot busy. After ten minutes ready, another machine may take
/// it, and a release starts the ten minutes again.
#[test]
fn a_ticket_holding_master_leaves_a_busy_culprit_machine_after_ten_minutes() {
    let mut conn = two_machines();
    let id = file(&mut conn, &[("regression", &[], &[])]).remove(0);
    let id = id.as_str();
    set(&conn, id, "labels", r#"["regression","machine:cygnus"]"#);
    set(&conn, id, "fallback", 1);
    let affinity = json!({"culprit_affinity": {
        "landing": {"machine": "m-2", "provider": "claude"},
        "machine_label": "machine:cygnus",
        "added_label": true,
    }});
    set(&conn, id, "metadata", affinity.to_string());
    // cygnus registered at the start, so the hub still counts it as heard from throughout.
    let (_, early) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(599.0));
    assert_eq!(early, Value::Null);
    let (_, taken) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(600.0));
    assert_eq!(taken["ticket"], id);
    post(
        &mut conn,
        "/claims",
        &claim_reserved(&taken, "local_a"),
        at(601.0),
    );
    post(&mut conn, "/release", &release(id, "local_a"), at(610.0));
    let (_, early) = post(&mut conn, "/next", &free("m-1", &["local_b"]), at(1209.0));
    assert_eq!(early, Value::Null);
    let (_, taken) = post(&mut conn, "/next", &free("m-1", &["local_b"]), at(1210.0));
    assert_eq!(taken["ticket"], id);
}

#[test]
fn a_reverted_landing_can_leave_its_transcript_after_ten_minutes() {
    use crate::upkeep::{filing::Author, reverted};
    use ignite_core::protocol::hub::Reverted;
    use ignite_core::tipround::CulpritSearch;

    for inherit_machine in [false, true] {
        let mut conn = two_machines();
        let id = file(&mut conn, &[("product landing", &[], &[])]).remove(0);
        let worker = "cli-claude-12345678";
        let claim = super::tests::claim(id.as_str(), worker);
        assert_eq!(post(&mut conn, "/claims", &claim, start()).0, 200);
        let done = landed(id.as_str(), worker, "first landing");
        assert_eq!(post(&mut conn, "/landed", &done, at(10.0)).0, 200);
        if inherit_machine {
            let epic = tickets::load(&conn, id.as_str())
                .unwrap()
                .unwrap()
                .parent
                .unwrap();
            set(
                &conn,
                epic.as_str(),
                "labels",
                r#"["machine:jarvis","provider:codex"]"#,
            );
        }
        let report = Reverted {
            ticket: Some(id.clone()),
            landed: vec!["3a9e4c1".parse().unwrap()],
            revert: "c0dec01".parse().unwrap(),
            checks: vec!["rust:a".parse().unwrap()],
            output: "failed to build".to_owned(),
            search: CulpritSearch::OneCandidate,
            machine: "jarvis".to_owned(),
        };
        let author = Author {
            actor: "m-1",
            machine: "m-1",
        };
        reverted::file(&mut conn, author, &report, at(900.0)).unwrap();
        let mut elsewhere = free("m-2", &["local_windows"]);
        elsewhere["os"] = json!("windows");
        let (_, early) = post(&mut conn, "/next", &elsewhere, at(1499.0));
        assert_eq!(early, Value::Null, "the window starts at the revert");

        if inherit_machine {
            let (_, wrong_machine) = post(&mut conn, "/next", &elsewhere, at(1500.0));
            assert_eq!(wrong_machine, Value::Null);
            let (_, wrong_provider) = post(
                &mut conn,
                "/next",
                &free("m-1", &["local_claude"]),
                at(1500.0),
            );
            assert_eq!(wrong_provider, Value::Null);
        } else {
            let (_, wrong_provider_early) = post(
                &mut conn,
                "/next",
                &free_app(&["local_codex"], "codex"),
                at(1499.0),
            );
            assert_eq!(wrong_provider_early, Value::Null);
        }
        let mut replacement = free_app(&["local_codex"], "codex");
        if !inherit_machine {
            replacement["machine"] = json!("m-2");
            replacement["os"] = json!("windows");
        }
        let (_, fresh) = post(&mut conn, "/next", &replacement, at(1500.0));
        assert_eq!(fresh["ticket"], id.as_str());
        assert_eq!(fresh["session"], "local_codex");
    }
}

#[test]
fn a_release_for_a_machine_replaces_the_machine_pin() {
    let mut conn = two_machines();
    let id = file(&mut conn, &[("needs cygnus", &[], &[])]).remove(0);
    let (_, reservation) = post(&mut conn, "/next", &free("m-1", &["local_a"]), start());
    post(
        &mut conn,
        "/claims",
        &claim_reserved(&reservation, "local_a"),
        at(1.0),
    );
    set(
        &conn,
        id.as_str(),
        "labels",
        r#"["machine:jarvis","provider:claude"]"#,
    );
    let mut body = release(id.as_str(), "local_a");
    body["needs"] = json!("cygnus");
    assert_eq!(post(&mut conn, "/release", &body, at(2.0)).0, 200);
    let ticket = tickets::load(&conn, id.as_str()).unwrap().unwrap();
    assert_eq!(ticket.labels, ["provider:claude", "machine:cygnus"]);
    let (_, none) = post(&mut conn, "/next", &free("m-1", &["local_b"]), at(3.0));
    assert_eq!(none, Value::Null);
}

#[test]
fn a_lanes_next_ticket_pinned_elsewhere_is_not_handed_to_the_same_session() {
    let mut conn = two_machines();
    let ids = file(
        &mut conn,
        &[("first", &["lane:x"], &[]), ("second", &["lane:x"], &[0])],
    );
    set(
        &conn,
        ids[1].as_str(),
        "labels",
        r#"["lane:x","machine:cygnus"]"#,
    );
    let (_, reservation) = post(&mut conn, "/next", &free("m-1", &["local_a"]), start());
    assert_eq!(reservation["ticket"], ids[0].as_str());
    post(
        &mut conn,
        "/claims",
        &claim_reserved(&reservation, "local_a"),
        at(5.0),
    );
    let (status, reply) = post(
        &mut conn,
        "/landed",
        &landed(ids[0].as_str(), "local_a", "done"),
        at(60.0),
    );
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["next"], Value::Null, "{reply}");
}

#[test]
fn an_untiered_child_runs_on_its_epics_tier_and_effort() {
    let mut conn = two_machines();
    let (epic, ids) = super::tests::file_under(
        &mut conn,
        super::tests::Parent::Epic(Some(2)),
        &[("untiered", &[], &[]), ("own tier", &[], &[])],
    );
    let epic = epic.unwrap();
    set(
        &conn,
        epic.as_str(),
        "labels",
        r#"["tier:opus","effort:medium"]"#,
    );
    set(&conn, ids[1].as_str(), "labels", r#"["tier:light"]"#);

    // The daemon reads the tier and effort it starts the worker with from the ticket's detail.
    let detail = |id: &ignite_core::ids::TicketId| {
        tickets::get(&conn, id.as_str(), false, false, start())
            .unwrap()
            .unwrap()
            .model_labels
    };
    let inherited = detail(&ids[0]);
    assert_eq!(
        (inherited.tier.as_deref(), inherited.effort.as_deref()),
        (Some("opus"), Some("medium"))
    );
    let own = detail(&ids[1]);
    assert_eq!(
        (own.tier.as_deref(), own.effort.as_deref()),
        (Some("light"), Some("medium"))
    );

    // A worker whose provider has no `opus` model passes over the untiered child, which would
    // otherwise come first, and takes the child with its own `light` tier.
    let mut light_only = free("m-1", &["local_a"]);
    light_only["idle_workers"][0]["models"] = json!(["light", "sonnet"]);
    let (_, offer) = post(&mut conn, "/next", &light_only, start());
    assert_eq!(offer["ticket"], ids[1].as_str());
    light_only["idle_workers"][0]["session"] = json!("local_b");
    let (_, none) = post(&mut conn, "/next", &light_only, at(1.0));
    assert_eq!(none, Value::Null);
    // A worker that runs `opus` takes the untiered child.
    let (_, offer) = post(&mut conn, "/next", &free("m-1", &["local_c"]), at(2.0));
    assert_eq!(offer["ticket"], ids[0].as_str());
}

/// Reverts the landing of `id`, as a tip round that found it broke a check does.
fn revert(conn: &mut Connection, id: &str, now: f64) {
    use crate::upkeep::{filing::Author, reverted};
    use ignite_core::protocol::hub::Reverted;
    use ignite_core::tipround::CulpritSearch;
    let report = Reverted {
        ticket: Some(id.parse().unwrap()),
        landed: vec!["3a9e4c1".parse().unwrap()],
        revert: "c0dec01".parse().unwrap(),
        checks: vec!["rust:a".parse().unwrap()],
        output: "failed to build".to_owned(),
        search: CulpritSearch::OneCandidate,
        machine: "jarvis".to_owned(),
    };
    let author = Author {
        actor: "m-1",
        machine: "m-1",
    };
    reverted::file(conn, author, &report, at(now)).unwrap();
}

/// cygnus, a Windows machine, asking for work for one idle Claude worker.
fn cygnus_asks() -> Value {
    let mut asking = free("m-2", &["local_windows"]);
    asking["os"] = json!("windows");
    asking
}

/// Seen on 2026-12-09: a revert took a justiciar ticket from the worker holding it, which
/// pinned it to the machine with the transcript, and another machine claimed it two minutes
/// later because the ten minutes were measured from a release two hours before. They start at
/// the revert, and once another machine starts the work fresh, the affinity is gone.
#[test]
fn a_reverted_ticket_taken_from_its_worker_waits_for_its_transcripts_machine() {
    let mut conn = two_machines();
    let id = file(&mut conn, &[("landings frozen", &[], &[])]).remove(0);
    let id = id.as_str();
    set(&conn, id, "fallback", 1);
    let landing = json!({"cli_landing": {"machine": "m-1", "provider": "claude"}});
    set(&conn, id, "metadata", landing.to_string());
    let first = "cli-claude-0000aaaa";
    assert_eq!(
        post(&mut conn, "/claims", &claim(id, first), at(1.0)).0,
        200
    );
    assert_eq!(
        post(&mut conn, "/release", &release(id, first), at(2.0)).0,
        200
    );
    let second = "cli-claude-0000bbbb";
    assert_eq!(
        post(&mut conn, "/claims", &claim(id, second), at(800.0)).0,
        200
    );
    revert(&mut conn, id, 900.0);
    let ticket = tickets::load(&conn, id).unwrap().unwrap();
    assert!(ticket.labels.contains(&"machine:jarvis".to_owned()));
    let (_, early) = post(&mut conn, "/next", &cygnus_asks(), at(1499.0));
    assert_eq!(early, Value::Null, "the ten minutes start at the revert");
    let (_, fresh) = post(&mut conn, "/next", &cygnus_asks(), at(1500.0));
    assert_eq!(fresh["ticket"], id);
    let mut taken = claim_reserved(&fresh, "local_windows");
    taken["machine"] = json!("m-2");
    assert_eq!(post(&mut conn, "/claims", &taken, at(1501.0)).0, 200);
    let ticket = tickets::load(&conn, id).unwrap().unwrap();
    assert!(!ticket.metadata.contains_key("culprit_affinity"));
    assert!(!ticket.labels.contains(&"machine:jarvis".to_owned()));
}

/// jarvis asking for work with room for two workers, as a daemon with CLI providers does.
fn jarvis_room() -> Value {
    let mut ask = free("m-1", &[]);
    ask.as_object_mut().unwrap().remove("idle_workers");
    ask["room"] = json!({"start": 2, "providers": [
        {"name": "claude", "tiers": ["opus", "sonnet", "high", "light"]},
        {"name": "codex", "tiers": ["opus", "sonnet", "high", "light"]},
    ]});
    ask
}

/// A CLI session on jarvis that holds `id` gives it back without the release counting against
/// it, as one that waits for a landings freeze to end does.
fn parked_on_jarvis(conn: &mut Connection, id: &str, worker: &str) {
    assert_eq!(post(conn, "/claims", &claim(id, worker), at(1.0)).0, 200);
    let mut body = release(id, worker);
    body["cause"] = json!("landing-freeze");
    body["branch"] = json!(format!("refs/ignite/tickets/{id}"));
    assert_eq!(post(conn, "/release", &body, at(10.0)).0, 200);
}

/// A ticket given back by a CLI session goes back to that session on its machine, so the daemon
/// continues its transcript, for ten minutes; then any machine may start it fresh.
#[test]
fn a_parked_ticket_goes_back_to_the_session_that_parked_it() {
    let worker = "cli-claude-1234abcd";
    let mut conn = two_machines();
    let id = file(&mut conn, &[("parked", &[], &[])]).remove(0);
    let id = id.as_str();
    parked_on_jarvis(&mut conn, id, worker);
    let ticket = tickets::load(&conn, id).unwrap().unwrap();
    assert_eq!(
        ticket.metadata["last_holder"],
        json!({"session": worker, "machine": "m-1", "name": "jarvis", "provider": "claude"})
    );
    let (_, elsewhere) = post(&mut conn, "/next", &cygnus_asks(), at(609.0));
    assert_eq!(elsewhere, Value::Null);
    let (_, continued) = post(&mut conn, "/next", &jarvis_room(), at(20.0));
    assert_eq!(continued["ticket"], id, "{continued}");
    assert_eq!(continued["session"], worker);
    assert_eq!(continued["provider"], "claude");

    let mut conn = two_machines();
    let id = file(&mut conn, &[("parked", &[], &[])]).remove(0);
    let id = id.as_str();
    parked_on_jarvis(&mut conn, id, worker);
    let (_, fresh) = post(&mut conn, "/next", &cygnus_asks(), at(610.0));
    assert_eq!(fresh["ticket"], id);
    assert_eq!(fresh["session"], "local_windows");
}

/// A worker that gave up on a ticket counts against it, and a fresh session takes it next.
#[test]
fn a_counted_release_leaves_no_session_to_continue() {
    let worker = "cli-claude-1234abcd";
    let mut conn = two_machines();
    let id = file(&mut conn, &[("hard", &[], &[])]).remove(0);
    let id = id.as_str();
    assert_eq!(
        post(&mut conn, "/claims", &claim(id, worker), at(1.0)).0,
        200
    );
    assert_eq!(
        post(&mut conn, "/release", &release(id, worker), at(10.0)).0,
        200
    );
    let ticket = tickets::load(&conn, id).unwrap().unwrap();
    assert!(!ticket.metadata.contains_key("last_holder"));
    let (_, fresh) = post(&mut conn, "/next", &cygnus_asks(), at(20.0));
    assert_eq!(fresh["ticket"], id);
}
