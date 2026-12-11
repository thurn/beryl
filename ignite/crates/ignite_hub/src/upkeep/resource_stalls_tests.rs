use ignite_core::capacity::BYTES_PER_GIB;
use ignite_core::config::Os;
use ignite_core::protocol::machine_state::{
    MachineSnapshot, PROVIDER_WAIT, ReclaimableDisk, StartBlock,
};
use ignite_core::protocol::tickets::Status;
use ignite_core::time::Timestamp;
use ignite_store::hub::{self, machine_snapshots};
use rusqlite::{Connection, params};

use super::Upkeep;
use super::tests::{all_tickets, comment_count, ticket};

fn at(minute: u32) -> Timestamp {
    Timestamp::EPOCH.plus_seconds(60.0 * f64::from(minute))
}

fn machine(conn: &Connection, id: &str, os: Os) {
    conn.execute(
        "INSERT INTO machines (id, name, os, cores, memory_mb, families, version, last_seen)
         VALUES (?1, ?1, ?2, 8, 16000, '[]', 'v1', ?3)",
        params![id, os.as_str(), at(0).to_string()],
    )
    .unwrap();
}

fn healthy() -> MachineSnapshot {
    MachineSnapshot {
        at: at(0),
        free_disk_gib: Some(200),
        reclaimable: None,
        last_disk_cleanup_at: None,
        next_ticket: Some("Tabcd".parse().unwrap()),
        next_ticket_disk_gib: Some(106),
        start_block: None,
        start_reason: None,
        cpu_percent: Some(30),
        queued_cores: 0,
        swap_used_mb: Some(0),
        idle_workers: 0,
        working_workers: 8,
        stalled_workers: 0,
        down_workers: 0,
        ready_tickets: 1,
        active_memory_pressure: Some(false),
        fseventsd_rss_mib: None,
        state_free_bytes: None,
    }
}

fn disk_blocked() -> MachineSnapshot {
    MachineSnapshot {
        free_disk_gib: Some(65),
        start_block: Some(StartBlock::Disk),
        start_reason: Some("Starts blocked on disk".to_owned()),
        ..healthy()
    }
}

fn record(
    conn: &Connection,
    machine: &str,
    minutes: std::ops::RangeInclusive<u32>,
    mut snapshot: MachineSnapshot,
) {
    for minute in minutes {
        snapshot.at = at(minute);
        machine_snapshots::record(conn, machine, &snapshot, None).unwrap();
        // A snapshot arrives with a heartbeat, so the machine is not silent.
        conn.execute(
            "UPDATE machines SET last_seen = ?1 WHERE id = ?2",
            params![at(minute).to_string(), machine],
        )
        .unwrap();
    }
}

#[test]
fn reclaimable_disk_with_thirteen_idle_workers_files_one_ticket_and_clears() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-disk", Os::Macos);
    let blocked = MachineSnapshot {
        reclaimable: Some(ReclaimableDisk {
            bytes: 800_000_000_000,
            measured_at: at(0),
        }),
        idle_workers: 13,
        ready_tickets: 4,
        ..disk_blocked()
    };
    record(&conn, "m-disk", 0..=14, blocked.clone());
    assert!(
        upkeep
            .pass(&mut conn, at(14))
            .unwrap()
            .tickets_filed
            .is_empty()
    );

    record(&conn, "m-disk", 15..=15, blocked.clone());
    let first = upkeep.pass(&mut conn, at(15)).unwrap();
    assert_eq!(first.tickets_filed.len(), 1);
    let id = &first.tickets_filed[0];
    let filed = ticket(&conn, id);
    assert_eq!(filed.priority, 0);
    assert_eq!(filed.status, Status::Open);
    assert!(filed.labels.contains(&"justiciar".to_owned()));
    assert!(filed.title.contains("Disk handling stalled"));
    for reading in [
        "13 idle",
        "Ready tickets: 4",
        "65 GiB free",
        "745.1 GiB reclaimable",
        "needs 106 GiB free",
        "root cause",
    ] {
        assert!(filed.body.contains(reading), "{reading}: {}", filed.body);
    }
    assert!(
        upkeep
            .pass(&mut conn, at(15))
            .unwrap()
            .tickets_filed
            .is_empty()
    );

    record(&conn, "m-disk", 16..=30, blocked);
    assert_eq!(
        upkeep
            .pass(&mut conn, at(30))
            .unwrap()
            .tickets_filed
            .as_slice(),
        std::slice::from_ref(id)
    );
    assert_eq!(all_tickets(&conn, at(30)).len(), 1);
    assert_eq!(comment_count(&conn, id), 1);

    // Silence and a short healthy run on either side of a gap do not count as an hour.
    assert!(
        upkeep
            .pass(&mut conn, at(90))
            .unwrap()
            .tickets_closed
            .is_empty()
    );
    record(&conn, "m-disk", 91..=120, healthy());
    record(&conn, "m-disk", 125..=184, healthy());
    assert!(
        upkeep
            .pass(&mut conn, at(184))
            .unwrap()
            .tickets_closed
            .is_empty()
    );
    record(&conn, "m-disk", 185..=185, healthy());
    assert_eq!(
        upkeep
            .pass(&mut conn, at(185))
            .unwrap()
            .tickets_closed
            .as_slice(),
        std::slice::from_ref(id)
    );
    assert_eq!(ticket(&conn, id).status, Status::Closed);
}

#[test]
fn disk_that_stays_blocked_after_cleanup_files_with_its_timestamp() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-cleanup", Os::Macos);
    record(
        &conn,
        "m-cleanup",
        0..=14,
        MachineSnapshot {
            // One GiB is insufficient to close the 41 GiB shortfall.
            reclaimable: Some(ReclaimableDisk {
                bytes: BYTES_PER_GIB,
                measured_at: at(0),
            }),
            ..disk_blocked()
        },
    );
    assert!(
        upkeep
            .pass(&mut conn, at(14))
            .unwrap()
            .tickets_filed
            .is_empty()
    );
    record(&conn, "m-cleanup", 15..=15, disk_blocked());
    assert!(
        upkeep
            .pass(&mut conn, at(15))
            .unwrap()
            .tickets_filed
            .is_empty()
    );
    record(
        &conn,
        "m-cleanup",
        16..=16,
        MachineSnapshot {
            last_disk_cleanup_at: Some(at(16)),
            ..disk_blocked()
        },
    );
    let filed = upkeep.pass(&mut conn, at(16)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    let filed = ticket(&conn, &filed[0]);
    assert!(filed.title.contains("Disk handling stalled"));
    assert!(filed.body.contains(&format!("after cleanup at {}", at(16))));
}

#[test]
fn idle_with_work_ignores_pauses_and_ignites_own_emergency_tickets() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    for id in ["m-a", "m-b"] {
        machine(&conn, id, Os::Macos);
        let idle = MachineSnapshot {
            idle_workers: 1,
            ..healthy()
        };
        record(&conn, id, 0..=9, idle.clone());
        record(
            &conn,
            id,
            10..=20,
            MachineSnapshot {
                start_block: Some(StartBlock::Paused),
                ..idle.clone()
            },
        );
        record(
            &conn,
            id,
            21..=31,
            MachineSnapshot {
                next_ticket: Some("Jabcd".parse().unwrap()),
                next_ticket_disk_gib: None,
                ..idle.clone()
            },
        );
        record(&conn, id, 32..=41, idle);
    }
    for minute in [9, 20, 31, 41] {
        assert!(
            upkeep
                .pass(&mut conn, at(minute))
                .unwrap()
                .tickets_filed
                .is_empty(),
            "filed at minute {minute}"
        );
    }
    for id in ["m-a", "m-b"] {
        record(
            &conn,
            id,
            42..=42,
            MachineSnapshot {
                idle_workers: 1,
                ..healthy()
            },
        );
    }
    let filed = upkeep.pass(&mut conn, at(42)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 2);
    assert_ne!(filed[0], filed[1]);
    assert_eq!(
        ticket(&conn, &filed[0]).title,
        "Workers idle with work on m-a"
    );
    assert_eq!(
        ticket(&conn, &filed[1]).title,
        "Workers idle with work on m-b"
    );
    for id in ["m-a", "m-b"] {
        record(&conn, id, 43..=103, healthy());
    }
    let closed = upkeep.pass(&mut conn, at(103)).unwrap().tickets_closed;
    assert_eq!(closed.len(), 2);
    assert!(filed.iter().all(|id| closed.contains(id)));
}

#[test]
fn corroborated_pacing_and_memory_blocks_file_only_a_pressure_ticket() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-pressure", Os::Macos);
    let idle = MachineSnapshot {
        idle_workers: 13,
        ready_tickets: 37,
        ..healthy()
    };
    record(
        &conn,
        "m-pressure",
        0..=14,
        MachineSnapshot {
            start_block: Some(StartBlock::Pacing),
            queued_cores: 9,
            ..idle.clone()
        },
    );
    let memory = MachineSnapshot {
        start_block: Some(StartBlock::Memory),
        swap_used_mb: Some(12_288),
        active_memory_pressure: Some(true),
        ..idle
    };
    record(&conn, "m-pressure", 15..=29, memory.clone());
    for minute in [10, 29] {
        assert!(
            upkeep
                .pass(&mut conn, at(minute))
                .unwrap()
                .tickets_filed
                .is_empty()
        );
    }

    record(&conn, "m-pressure", 30..=30, memory);
    let filed = upkeep.pass(&mut conn, at(30)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    assert_eq!(
        ticket(&conn, &filed[0]).title,
        "Oversubscription persisting on m-pressure"
    );
    assert_eq!(all_tickets(&conn, at(30)).len(), 1);
}

#[test]
fn sustained_build_queue_waits_escalate_as_pressure_even_with_few_queued_cores() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-queue", Os::Macos);
    let blocked = MachineSnapshot {
        idle_workers: 13,
        ready_tickets: 37,
        queued_cores: 2,
        cpu_percent: Some(100),
        start_block: Some(StartBlock::Pacing),
        start_reason: Some(
            "Tabcd waits for the build queue: ticket commands have waited 1121 s for cores"
                .to_owned(),
        ),
        ..healthy()
    };
    record(&conn, "m-queue", 0..=10, blocked.clone());
    let recovering = MachineSnapshot {
        cpu_percent: Some(42),
        start_reason: Some(
            "Tabcd waits for a healthy build queue: rechecking each round, up to 90 s \
             of recovery left once waits subside"
                .to_owned(),
        ),
        ..blocked
    };
    record(&conn, "m-queue", 11..=29, recovering.clone());
    for minute in [10, 29] {
        assert!(
            upkeep
                .pass(&mut conn, at(minute))
                .unwrap()
                .tickets_filed
                .is_empty()
        );
    }

    record(&conn, "m-queue", 30..=30, recovering.clone());
    let filed = upkeep.pass(&mut conn, at(30)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    assert_eq!(
        ticket(&conn, &filed[0]).title,
        "Oversubscription persisting on m-queue"
    );

    record(&conn, "m-queue", 31..=91, recovering);
    assert!(
        upkeep
            .pass(&mut conn, at(91))
            .unwrap()
            .tickets_closed
            .is_empty()
    );
    record(&conn, "m-queue", 92..=152, healthy());
    assert_eq!(
        upkeep.pass(&mut conn, at(152)).unwrap().tickets_closed,
        filed
    );
}

#[test]
fn active_memory_pressure_still_escalates_when_a_full_build_quota_explains_idle_workers() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-capped", Os::Macos);
    let capped = MachineSnapshot {
        idle_workers: 5,
        ready_tickets: 10,
        swap_used_mb: Some(12_288),
        start_block: Some(StartBlock::Pacing),
        start_reason: Some(
            "Tabcd waits for shared build cores on m-capped: 3 build tickets held, limit 3"
                .to_owned(),
        ),
        ..healthy()
    };
    record(&conn, "m-capped", 0..=30, capped.clone());
    assert!(
        upkeep
            .pass(&mut conn, at(30))
            .unwrap()
            .tickets_filed
            .is_empty()
    );

    record(
        &conn,
        "m-capped",
        31..=61,
        MachineSnapshot {
            active_memory_pressure: Some(true),
            ..capped
        },
    );
    let filed = upkeep.pass(&mut conn, at(61)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    assert_eq!(
        ticket(&conn, &filed[0]).title,
        "Oversubscription persisting on m-capped"
    );
}

#[test]
fn a_recovery_wait_behind_a_full_build_limit_does_not_escalate() {
    // Multivac ran at its build-ticket limit for over half an hour. Each 30 s core wait
    // restarted the queue's recovery interval, which the snapshot listed after the limit,
    // although no build ticket could have started anyway and memory pressure was normal.
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-busy", Os::Macos);
    let recovery = "waits for a healthy build queue: rechecking each round, up to 90 s \
                    of recovery left once waits subside";
    let at_limit = MachineSnapshot {
        idle_workers: 17,
        working_workers: 3,
        ready_tickets: 9,
        queued_cores: 4,
        cpu_percent: Some(87),
        swap_used_mb: Some(3_869),
        start_block: Some(StartBlock::Pacing),
        start_reason: Some(format!(
            "Tabcd waits for shared build cores on m-busy: 3 build tickets held, limit 3 \
             · {recovery}"
        )),
        ..healthy()
    };
    record(&conn, "m-busy", 0..=40, at_limit.clone());
    let pass = upkeep.pass(&mut conn, at(40)).unwrap();
    assert!(pass.tickets_filed.is_empty());

    // Below the limit, the same recovery wait is what holds build tickets back.
    record(
        &conn,
        "m-busy",
        41..=71,
        MachineSnapshot {
            start_reason: Some(format!("Tabcd {recovery}")),
            ..at_limit
        },
    );
    let filed = upkeep.pass(&mut conn, at(71)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    assert_eq!(
        ticket(&conn, &filed[0]).title,
        "Oversubscription persisting on m-busy"
    );
}

#[test]
fn a_deep_core_queue_behind_a_full_build_limit_does_not_escalate() {
    // Multivac held every new start at its build-ticket limit and build slots for half an
    // hour while the running tickets' commands queued 20 cores on a 10-core host. CPU stayed
    // at 69% and memory pressure was normal: the tickets were taking turns, and start pacing
    // could hold back nothing more.
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-busy", Os::Macos);
    let held = MachineSnapshot {
        idle_workers: 16,
        working_workers: 4,
        ready_tickets: 7,
        queued_cores: 20,
        cpu_percent: Some(69),
        swap_used_mb: Some(3_829),
        start_block: Some(StartBlock::Pacing),
        start_reason: Some(
            "Tabcd waits for a build slot on m-busy: no slot available to tickets (5 \
             configured) · waits for shared build cores on m-busy: 4 build tickets held, \
             limit 3"
                .to_owned(),
        ),
        ..healthy()
    };
    record(&conn, "m-busy", 0..=40, held.clone());
    assert!(
        upkeep
            .pass(&mut conn, at(40))
            .unwrap()
            .tickets_filed
            .is_empty()
    );

    // With starts still being admitted, the same queue is oversubscription.
    record(
        &conn,
        "m-busy",
        41..=71,
        MachineSnapshot {
            idle_workers: 0,
            start_block: None,
            start_reason: None,
            ..held
        },
    );
    let filed = upkeep.pass(&mut conn, at(71)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    assert_eq!(
        ticket(&conn, &filed[0]).title,
        "Oversubscription persisting on m-busy"
    );
}

#[test]
fn idle_workers_at_the_build_slot_limit_do_not_escalate() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-slots", Os::Windows);
    let idle = MachineSnapshot {
        free_disk_gib: Some(89),
        swap_used_mb: None,
        active_memory_pressure: None,
        next_ticket_disk_gib: None,
        idle_workers: 37,
        working_workers: 3,
        ready_tickets: 2,
        ..healthy()
    };
    record(
        &conn,
        "m-slots",
        0..=10,
        MachineSnapshot {
            start_block: Some(StartBlock::Trees),
            start_reason: Some("Tabcd waits for a build slot on m-slots: 2 of 2 held".to_owned()),
            ..idle.clone()
        },
    );
    assert!(
        upkeep
            .pass(&mut conn, at(10))
            .unwrap()
            .tickets_filed
            .is_empty()
    );

    record(
        &conn,
        "m-slots",
        11..=21,
        MachineSnapshot {
            start_block: Some(StartBlock::Trees),
            start_reason: Some("No ticket tree is free".to_owned()),
            ..idle
        },
    );
    let filed = upkeep.pass(&mut conn, at(21)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    assert_eq!(
        ticket(&conn, &filed[0]).title,
        "Workers idle with work on m-slots"
    );
}

#[test]
fn idle_workers_during_a_shared_failure_hold_or_a_provider_wait_do_not_escalate() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let shared = (
        StartBlock::SharedFailure,
        "2 workers failed client-test:a the same way, so only tickets that hold master back start"
            .to_owned(),
    );
    let provider = (
        StartBlock::Workers,
        format!("Tabcd {PROVIDER_WAIT}: it offers none, as after a restart until a probe passes"),
    );
    for (id, (block, reason)) in [("m-held", shared), ("m-probe", provider)] {
        machine(&conn, id, Os::Macos);
        let held = MachineSnapshot {
            idle_workers: 17,
            working_workers: 3,
            ready_tickets: 21,
            start_block: Some(block),
            start_reason: Some(reason),
            ..healthy()
        };
        record(&conn, id, 0..=20, held);
    }
    assert!(
        upkeep
            .pass(&mut conn, at(20))
            .unwrap()
            .tickets_filed
            .is_empty()
    );
}

#[test]
fn an_idle_escalation_needs_healthy_dispatch_samples_to_clear() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-idle", Os::Macos);
    let idle = MachineSnapshot {
        start_block: Some(StartBlock::Pacing),
        queued_cores: 8,
        swap_used_mb: Some(4_096),
        idle_workers: 1,
        ..healthy()
    };
    record(&conn, "m-idle", 0..=10, idle.clone());
    let filed = upkeep.pass(&mut conn, at(10)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    assert_eq!(
        ticket(&conn, &filed[0]).title,
        "Workers idle with work on m-idle"
    );

    record(
        &conn,
        "m-idle",
        11..=71,
        MachineSnapshot {
            queued_cores: 9,
            ..idle
        },
    );
    let report = upkeep.pass(&mut conn, at(71)).unwrap();
    assert_eq!(report.tickets_filed.len(), 1);
    assert_eq!(
        ticket(&conn, &report.tickets_filed[0]).title,
        "Oversubscription persisting on m-idle"
    );
    assert_eq!(ticket(&conn, &filed[0]).status, Status::Open);

    record(&conn, "m-idle", 72..=132, healthy());
    let closed = upkeep.pass(&mut conn, at(132)).unwrap().tickets_closed;
    assert!(closed.contains(&filed[0]));
    assert_eq!(ticket(&conn, &filed[0]).status, Status::Closed);
}

#[test]
fn sustained_active_memory_pressure_clears_after_observed_recovery_with_retained_swap() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-pressure", Os::Macos);
    let retained_swap = MachineSnapshot {
        queued_cores: 8,
        swap_used_mb: Some(13_535),
        ..healthy()
    };
    record(&conn, "m-pressure", 0..=30, retained_swap.clone());
    let pressed = MachineSnapshot {
        active_memory_pressure: Some(true),
        ..healthy()
    };
    record(&conn, "m-pressure", 31..=60, pressed.clone());
    for minute in [30, 60] {
        assert!(
            upkeep
                .pass(&mut conn, at(minute))
                .unwrap()
                .tickets_filed
                .is_empty()
        );
    }
    record(&conn, "m-pressure", 61..=61, pressed);
    let filed = upkeep.pass(&mut conn, at(61)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    let incident = ticket(&conn, &filed[0]);
    assert!(incident.body.contains("OS memory pressure: active"));
    assert!(incident.body.contains("0 MB swap"));

    record(
        &conn,
        "m-pressure",
        62..=122,
        MachineSnapshot {
            active_memory_pressure: None,
            ..healthy()
        },
    );
    let unknown = upkeep.pass(&mut conn, at(122)).unwrap();
    assert!(unknown.tickets_closed.is_empty());
    assert!(unknown.tickets_filed.is_empty());
    record(&conn, "m-pressure", 123..=183, retained_swap);
    assert_eq!(
        upkeep.pass(&mut conn, at(183)).unwrap().tickets_closed,
        filed
    );
    assert_eq!(ticket(&conn, &filed[0]).status, Status::Closed);
}

#[test]
fn queue_pressure_clears_on_hosts_that_do_not_report_swap() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-windows", Os::Windows);
    let normal = MachineSnapshot {
        swap_used_mb: None,
        active_memory_pressure: None,
        ..healthy()
    };
    record(
        &conn,
        "m-windows",
        0..=30,
        MachineSnapshot {
            queued_cores: 9,
            ..normal.clone()
        },
    );
    let filed = upkeep.pass(&mut conn, at(30)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);

    record(&conn, "m-windows", 31..=91, normal);
    assert_eq!(
        upkeep.pass(&mut conn, at(91)).unwrap().tickets_closed,
        filed
    );
}

#[test]
fn cleanup_with_slot_based_admission_uses_observed_free_disk() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    machine(&conn, "m-slots", Os::Macos);
    let blocked = MachineSnapshot {
        free_disk_gib: Some(10),
        next_ticket_disk_gib: None,
        start_block: Some(StartBlock::Trees),
        start_reason: Some("Tabcd waits for a build slot on m-slots: 2 of 2 held".to_owned()),
        ..healthy()
    };
    record(&conn, "m-slots", 0..=4, blocked.clone());
    record(
        &conn,
        "m-slots",
        5..=15,
        MachineSnapshot {
            last_disk_cleanup_at: Some(at(5)),
            ..blocked
        },
    );
    let filed = upkeep.pass(&mut conn, at(15)).unwrap().tickets_filed;
    assert_eq!(filed.len(), 1);
    let report = ticket(&conn, &filed[0]);
    assert!(report.body.contains("free disk stayed at or below 10 GiB"));
    assert!(report.body.contains("waits for a build slot"));

    record(
        &conn,
        "m-slots",
        16..=76,
        MachineSnapshot {
            next_ticket_disk_gib: None,
            ..healthy()
        },
    );
    assert_eq!(
        upkeep.pass(&mut conn, at(76)).unwrap().tickets_closed,
        filed
    );
}
