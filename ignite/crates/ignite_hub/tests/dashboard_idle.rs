//! Idle fleet machine alerts in the home page's attention section.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::Connection;

use ignite_core::capacity::{BuildSpaceReport, CapacityReport, ProviderCapacity};
use ignite_core::config::Os;
use ignite_core::dispatch_pressure::{BUILD_QUEUE_RECOVERY_WAIT, DispatchPressure};
use ignite_core::fleet::{FleetSettings, MachineState, ProviderSample, ProviderSetting};
use ignite_core::ids::{MachineId, SessionId};
use ignite_core::protocol::hub::{IdleWorker, MachineFree, ProviderOffer, Room};
use ignite_core::protocol::machine_state::{MachineSnapshot, StartBlock};
use ignite_core::time::Timestamp;
use ignite_hub::dashboard::serve::serve;
use ignite_hub::routes::Request;
use ignite_store::hub::{
    self, fleet, fleet_settings, machine_asks, machine_snapshots, provider_usage,
};

const NOW: &str = "2026-11-17T12:00:00.000Z";
const RECENT: &str = "2026-11-17T11:59:30.000Z";

fn now() -> Timestamp {
    Timestamp::parse(NOW).unwrap()
}

fn page(conn: &Connection, path: &str) -> String {
    let request = Request {
        method: "GET".to_owned(),
        path: path.to_owned(),
        query: Vec::new(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let response = serve(conn, &request, "proj", now())
        .unwrap_or_else(|| panic!("no dashboard route for {path}"));
    assert_eq!(response.status, 200, "{path}");
    String::from_utf8(response.body).unwrap()
}

fn attention(conn: &Connection) -> Option<String> {
    let body = page(conn, "/");
    let start = body.find("id=\"attention\"")?;
    Some(body[start..].split("</section>").next().unwrap().to_owned())
}

fn open_hub() -> Connection {
    let conn = hub::open_in_memory().unwrap();
    let mut settings = FleetSettings::default();
    settings.providers.insert(
        "claude".to_owned(),
        ProviderSetting {
            enabled: true,
            share: 100,
            stop_percent: 99,
            ..ProviderSetting::default()
        },
    );
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('fleet', ?1)",
        [serde_json::to_string(&settings).unwrap()],
    )
    .unwrap();
    conn
}

fn insert_machine(conn: &Connection, id: &str, name: &str, os: &str, last_seen: &str) {
    conn.execute(
        "INSERT INTO machines (id, name, os, cores, memory_mb, families, version, last_seen, cli_apps)
         VALUES (?1, ?2, ?3, 16, 65536, '[]', 'abc1234', ?4, '[\"claude\"]')",
        (id, name, os, last_seen),
    )
    .unwrap();
}

fn claude_provider() -> ProviderCapacity {
    let mut model_ids = BTreeMap::new();
    model_ids.insert("high".to_owned(), "claude-opus-4".to_owned());
    model_ids.insert("light".to_owned(), "claude-sonnet-4".to_owned());
    ProviderCapacity {
        name: "claude".to_owned(),
        tiers: vec!["light".to_owned(), "high".to_owned()],
        probed: true,
        hold_reason: None,
        model_ids,
        default_model: Some("claude-opus-4".to_owned()),
    }
}

fn snapshot(
    at: Timestamp,
    start_block: Option<StartBlock>,
    start_reason: Option<&str>,
) -> MachineSnapshot {
    MachineSnapshot {
        at,
        free_disk_gib: Some(200),
        reclaimable: None,
        last_disk_cleanup_at: None,
        next_ticket: None,
        next_ticket_disk_gib: None,
        start_block,
        start_reason: start_reason.map(str::to_owned),
        cpu_percent: Some(10),
        queued_cores: 0,
        swap_used_mb: Some(0),
        idle_workers: 8,
        working_workers: 0,
        stalled_workers: 0,
        down_workers: 0,
        ready_tickets: 0,
        active_memory_pressure: Some(false),
        fseventsd_rss_mib: None,
        state_free_bytes: None,
    }
}

fn capacity_report(admit_cores: f64, worker_room: u32, build_free: u32) -> CapacityReport {
    CapacityReport {
        logical_cores: 16,
        physical_cores: 8,
        memory_mb: 65536,
        admit_cores,
        free_cores: admit_cores,
        outside_cores: Some(0),
        running_workers: Some(0),
        worker_room,
        free_memory_mb: Some(32768),
        memory_pressed: false,
        free_disk_gb: Some(200),
        disk_budget_gb: 0,
        disk_budget_source: None,
        build_space: Some(BuildSpaceReport {
            slots: 6,
            free: build_free,
            ceiling_gb: 60,
            largest_tree_bytes: None,
        }),
        slot_holders: BTreeSet::new(),
        queue_seconds: 0.0,
        outputs: Vec::new(),
        free_trees: vec![Vec::new(); 4],
        leased_trees: BTreeMap::new(),
        providers: vec![claude_provider()],
    }
}

fn record_capacity(conn: &Connection, machine: &str, at: Timestamp, report: &CapacityReport) {
    machine_snapshots::record(conn, machine, &snapshot(at, None, None), Some(report)).unwrap();
}

fn insert_open_ticket(conn: &Connection, id: &str, parent: Option<&str>, labels: &str) {
    conn.execute(
        "INSERT INTO tickets (id, parent, title, type, status, priority, labels, created_at,
                              updated_at, created_by, version)
         VALUES (?1, ?2, ?3, 'task', 'open', 2, ?4, '2026-11-16T00:00:00.000Z',
                 '2026-11-16T00:00:00.000Z', 'x', 1)",
        (id, parent, format!("Task {id}"), labels),
    )
    .unwrap();
}

fn insert_in_progress(conn: &Connection, id: &str, machine: &str) {
    conn.execute(
        "INSERT INTO tickets (id, title, type, status, priority, labels, machine, tree, claimed_at,
                              created_at, updated_at, created_by, version)
         VALUES (?1, ?2, 'task', 'in_progress', 2, '[]', ?3, ?4, '2026-11-17T11:00:00.000Z',
                 '2026-11-16T00:00:00.000Z', '2026-11-16T00:00:00.000Z', 'x', 1)",
        (id, format!("Working {id}"), machine, format!("tree-{id}")),
    )
    .unwrap();
}

#[test]
fn idle_fleet_machines_raise_an_attention_card_naming_them() {
    let conn = open_hub();
    let recent = Timestamp::parse(RECENT).unwrap();
    insert_machine(&conn, "m-j", "jarvis", "macos", RECENT);
    record_capacity(&conn, "m-j", recent, &capacity_report(8.8, 3, 6));

    let section = attention(&conn).expect("an attention section");
    assert!(
        section.contains(
            "jarvis is idle: it can take more tickets, but no eligible tickets are available"
        ),
        "{section}"
    );
    assert!(section.contains("href=\"/available\""), "{section}");

    insert_machine(&conn, "m-c", "cygnus", "linux", RECENT);
    record_capacity(&conn, "m-c", recent, &capacity_report(8.8, 3, 6));
    let section = attention(&conn).expect("an attention section");
    assert!(
        section.contains(
            "cygnus and jarvis are idle: they can take more tickets, but no eligible tickets are available"
        ),
        "{section}"
    );

    insert_machine(&conn, "m-m", "multivac", "macos", RECENT);
    record_capacity(&conn, "m-m", recent, &capacity_report(8.8, 3, 6));
    let section = attention(&conn).expect("an attention section");
    assert!(
        section.contains(
            "cygnus, jarvis and multivac are idle: they can take more tickets, but no eligible tickets are available"
        ),
        "{section}"
    );
}

#[test]
fn full_machines_and_machines_with_waiting_work_do_not_alert() {
    let conn = open_hub();
    let recent = Timestamp::parse(RECENT).unwrap();
    // 4.4 admitted cores gives a build limit of 2 tickets.
    insert_machine(&conn, "m-j", "jarvis", "macos", RECENT);
    record_capacity(&conn, "m-j", recent, &capacity_report(4.4, 3, 6));

    // Two waiting tickets fill jarvis's build limit of 2.
    insert_open_ticket(&conn, "t1", None, "[]");
    insert_open_ticket(&conn, "t2", None, "[]");
    assert!(attention(&conn).is_none());

    // With only one waiting ticket, jarvis still has room for a second.
    conn.execute("DELETE FROM tickets WHERE id = 't2'", [])
        .unwrap();
    let section = attention(&conn).expect("still room for one more");
    assert!(section.contains("jarvis is idle"), "{section}");

    // Once two build tickets are in progress, jarvis is at its build limit even with zero ready work.
    conn.execute("DELETE FROM tickets WHERE id = 't1'", [])
        .unwrap();
    insert_in_progress(&conn, "w1", "m-j");
    insert_in_progress(&conn, "w2", "m-j");
    assert!(attention(&conn).is_none());
}

#[test]
fn pinned_and_unallocated_work_leaves_unmatched_machines_idle() {
    let conn = open_hub();
    let recent = Timestamp::parse(RECENT).unwrap();
    insert_machine(&conn, "m-c", "cygnus", "linux", RECENT);
    insert_machine(&conn, "m-j", "jarvis", "macos", RECENT);
    // Each machine has build limit 2.
    record_capacity(&conn, "m-c", recent, &capacity_report(4.4, 3, 6));
    record_capacity(&conn, "m-j", recent, &capacity_report(4.4, 3, 6));

    // Two linux-pinned tickets fill cygnus, leaving jarvis with no eligible tickets.
    insert_open_ticket(&conn, "t1", None, r#"["machine:cygnus"]"#);
    insert_open_ticket(&conn, "t2", None, r#"["machine:cygnus"]"#);
    // A ticket under an epic with zero allocation is not offered to jarvis either.
    conn.execute(
        "INSERT INTO tickets (id, title, type, status, priority, labels, workers, created_at,
                              updated_at, created_by, version)
         VALUES ('e0', 'Zero allocation', 'epic', 'open', 2, '[]', 0,
                 '2026-11-16T00:00:00.000Z', '2026-11-16T00:00:00.000Z', 'x', 1)",
        [],
    )
    .unwrap();
    insert_open_ticket(&conn, "e0.1", Some("e0"), "[]");

    let section = attention(&conn).expect("jarvis is idle");
    assert!(section.contains("jarvis is idle"), "{section}");
    assert!(!section.contains("cygnus"), "{section}");
}

#[test]
fn paused_restricted_blocked_and_held_machines_do_not_alert() {
    let mut conn = open_hub();
    let recent = Timestamp::parse(RECENT).unwrap();
    insert_machine(&conn, "m-j", "jarvis", "macos", RECENT);
    record_capacity(&conn, "m-j", recent, &capacity_report(8.8, 3, 6));
    assert!(attention(&conn).unwrap().contains("jarvis is idle"));

    // Fleet pause suppresses idle alerts.
    fleet::set_fleet_pause(&conn, fleet::FleetPause::ExceptHoldingMaster, now()).unwrap();
    assert!(attention(&conn).is_none());
    fleet::set_fleet_pause(&conn, fleet::FleetPause::None, now()).unwrap();

    // ChecksOnly and Off machines already have their own attention cards and are not idle.
    fleet_settings::set_machine_state(&mut conn, "jarvis", MachineState::ChecksOnly, "op", now())
        .unwrap();
    assert!(!attention(&conn).unwrap().contains("is idle"));
    fleet_settings::set_machine_state(&mut conn, "jarvis", MachineState::Off, "op", now()).unwrap();
    assert!(!attention(&conn).unwrap().contains("is idle"));
    fleet_settings::set_machine_state(&mut conn, "jarvis", MachineState::Active, "op", now())
        .unwrap();

    // Draining or build-queue recovery prevents starting tickets.
    machine_snapshots::record(
        &conn,
        "m-j",
        &snapshot(
            recent.plus_seconds(1.0),
            Some(StartBlock::Draining),
            Some("draining"),
        ),
        Some(&capacity_report(8.8, 3, 6)),
    )
    .unwrap();
    assert!(attention(&conn).is_none());

    machine_snapshots::record(
        &conn,
        "m-j",
        &snapshot(
            recent.plus_seconds(2.0),
            Some(StartBlock::Pacing),
            Some(&format!("{BUILD_QUEUE_RECOVERY_WAIT}: 30 s left")),
        ),
        Some(&capacity_report(8.8, 3, 6)),
    )
    .unwrap();
    assert!(attention(&conn).is_none());

    // Memory pressure prevents starting tickets.
    let mut pressed = capacity_report(8.8, 3, 6);
    pressed.memory_pressed = true;
    record_capacity(&conn, "m-j", recent.plus_seconds(3.0), &pressed);
    assert!(attention(&conn).is_none());

    // Clear capacity back to idle, then test provider usage holds.
    record_capacity(
        &conn,
        "m-j",
        recent.plus_seconds(4.0),
        &capacity_report(8.8, 3, 6),
    );
    assert!(attention(&conn).unwrap().contains("jarvis is idle"));

    // A silent machine raises only the missing-heartbeat card, not an idle card.
    conn.execute(
        "UPDATE machines SET last_seen = '2026-11-17T11:40:00.000Z' WHERE id = 'm-j'",
        [],
    )
    .unwrap();
    let section = attention(&conn).expect("silent machine card");
    assert!(section.contains("jarvis has not reported"), "{section}");
    assert!(!section.contains("is idle"), "{section}");
    conn.execute(
        "UPDATE machines SET last_seen = ?1 WHERE id = 'm-j'",
        [RECENT],
    )
    .unwrap();
    assert!(attention(&conn).unwrap().contains("jarvis is idle"));

    // A hold on opus alone still leaves sonnet (tier:light) usable, so jarvis is still idle.
    provider_usage::record(
        &conn,
        &ProviderSample {
            machine: "m-j".parse().unwrap(),
            provider: "claude".to_owned(),
            at: now(),
            status: "ok".to_owned(),
            label: Some("Weekly · Opus".to_owned()),
            percent_used: Some(100.0),
            resets_at: Some("2026-11-20T00:00:00Z".to_owned()),
            note: None,
        },
    )
    .unwrap();
    assert!(attention(&conn).unwrap().contains("jarvis is idle"));

    // A hold across all models blocks every tier, so jarvis cannot take tickets.
    provider_usage::record(
        &conn,
        &ProviderSample {
            machine: "m-j".parse().unwrap(),
            provider: "claude".to_owned(),
            at: now(),
            status: "ok".to_owned(),
            label: Some("Weekly · all models".to_owned()),
            percent_used: Some(100.0),
            resets_at: Some("2026-11-20T00:00:00Z".to_owned()),
            note: None,
        },
    )
    .unwrap();
    let section = attention(&conn).expect("usage hold card remains");
    assert!(section.contains("usage hold"), "{section}");
    assert!(!section.contains("is idle"), "{section}");
}

#[test]
fn a_newer_capacity_report_overrides_an_older_ask_and_legacy_asks_work() {
    let conn = open_hub();
    let older = Timestamp::parse("2026-11-17T11:58:00.000Z").unwrap();
    let newer = Timestamp::parse(RECENT).unwrap();
    insert_machine(&conn, "m-j", "jarvis", "macos", RECENT);

    // Room-based ask says jarvis has room, so it alerts.
    let ask = MachineFree {
        machine: MachineId::new("m-j").unwrap(),
        os: Os::Macos,
        idle_workers: Vec::new(),
        free_ticket_trees: 3,
        free_cores: 8.8,
        admit_cores: Some(8.8),
        pressure: Some(DispatchPressure {
            build_slots: 6,
            build_slots_free: 6,
            ..DispatchPressure::default()
        }),
        families: Vec::new(),
        name: Some("jarvis".to_owned()),
        justiciar_only: false,
        master_only: false,
        explain: true,
        room: Some(Room {
            start: 3,
            providers: vec![ProviderOffer {
                name: "claude".to_owned(),
                tiers: vec!["light".to_owned()],
                model_ids: BTreeMap::new(),
                default_model: None,
            }],
            memory_pressed: false,
        }),
        offers: None,
        cloud: false,
        refuse_paths: Vec::new(),
    };
    machine_asks::record(&conn, &ask, Err("no ready ticket"), older).unwrap();
    assert!(attention(&conn).unwrap().contains("jarvis is idle"));

    // A newer heartbeat with worker_room == 0 (for example out of trees) clears the alert.
    record_capacity(&conn, "m-j", newer, &capacity_report(8.8, 0, 6));
    assert!(attention(&conn).is_none());

    // A legacy ask (no room, idle worker in workers table) also alerts when idle.
    insert_machine(&conn, "m-m", "multivac", "macos", RECENT);
    conn.execute(
        "INSERT INTO workers (machine, session, app, role, state, ticket)
         VALUES ('m-m', 'w-1', 'claude', 'worker', 'idle', NULL)",
        [],
    )
    .unwrap();
    let legacy = MachineFree {
        machine: MachineId::new("m-m").unwrap(),
        os: Os::Macos,
        idle_workers: vec![IdleWorker {
            session: SessionId::new("w-1").unwrap(),
            app: "claude".to_owned(),
            models: vec!["sonnet".to_owned()],
            model_ids: BTreeMap::new(),
            default_model: None,
        }],
        free_ticket_trees: 2,
        free_cores: 8.0,
        admit_cores: Some(8.0),
        pressure: Some(DispatchPressure {
            build_slots: 6,
            build_slots_free: 6,
            ..DispatchPressure::default()
        }),
        families: Vec::new(),
        name: Some("multivac".to_owned()),
        justiciar_only: false,
        master_only: false,
        explain: true,
        room: None,
        offers: None,
        cloud: false,
        refuse_paths: Vec::new(),
    };
    machine_asks::record(&conn, &legacy, Err("no ready ticket"), newer).unwrap();
    let section = attention(&conn).expect("multivac is idle");
    assert!(section.contains("multivac is idle"), "{section}");
    assert!(!section.contains("jarvis"), "{section}");
}
