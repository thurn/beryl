//! A snapshot written by the fixture builder reads back unchanged, with every table filled.

mod common;

use std::collections::BTreeMap;

use ignite_core::time::Timestamp;
use ignite_sim::fixture::FixtureBuilder;
use ignite_sim::snapshot::{
    Allocation, Build, CheckArea, CheckDay, CheckState, Edge, Emergency, Explore, Flake,
    MachineSpan, Manifest, OutsideLoad, Revert, Snapshot, TipCost, TipRound, TipRoundSpan,
};

fn full_fixture() -> FixtureBuilder {
    let mut b = FixtureBuilder::new()
        .machine("alpha", 16, 3)
        .machine("beta", 8, 2)
        .ticket("T1", true, &["core"])
        .ticket("T2", false, &["docs"])
        .claim("T1", "s1", "alpha", (1.0, 3.5), "landed")
        .command(
            "alpha",
            "T1",
            "s1",
            "test",
            "agent",
            Some("unit"),
            1.5,
            (40.0, 120.0),
        )
        .command(
            "alpha",
            "T1",
            "s1",
            "land",
            "land",
            None,
            3.0,
            (300.0, 900.5),
        )
        .check("unit:a", "unit", 1.5)
        .check("unit:b", "unit", 0.25)
        .record("unit:a", "core", 120, 3)
        .tip("c1", 3.6, Some(4.0), "verified")
        .regression("unit:a", "R1", "c1", "c0", 4.1)
        .defect(1, "unit:a", false, Some(("R1", 6.0)))
        .defect(2, "unit:b", true, None);
    let at = b.at(2.0);
    fill_other_tables(b.snapshot_mut(), at);
    b
}

/// One row in each table the builder has no helper for.
fn fill_other_tables(s: &mut Snapshot, at: Timestamp) {
    s.machine_states.push(MachineSpan {
        machine: "beta".into(),
        state: "checks-only".into(),
        began: at,
        ended: None,
    });
    s.outside_load.push(OutsideLoad {
        machine: "alpha".into(),
        at,
        outside_cores: 1.25,
        cpu_percent: 40.0,
        idle_workers: 1,
        working_workers: 2,
        ready_tickets: 7,
    });
    s.allocations.push(Allocation {
        epic: "E".into(),
        at,
        allocation: 0.5,
    });
    s.edges.push(Edge {
        ticket: "T2".into(),
        depends_on: "T1".into(),
    });
    s.builds.push(Build {
        command: 2,
        units: 300,
        rebuilt: 12,
        rebuilt_cpu_s: 80.0,
        total_cpu_s: 2000.0,
    });
    s.tip_rounds.push(TipRound {
        id: 1,
        commit_sha: "c1".into(),
        machine: "alpha".into(),
        at,
        wall_s: 600.0,
        ran: 40,
        cached: 10,
        checks_s: 400.0,
        listing_s: 20.0,
        building_s: 150.0,
        waiting_s: 30.0,
    });
    s.tip_round_spans.push(TipRoundSpan {
        round: 1,
        family: "unit".into(),
        phase: "building".into(),
        start_s: 0.0,
        end_s: 150.0,
    });
    s.tip_costs.push(TipCost {
        commit_sha: "c1".into(),
        family: "unit".into(),
        claim_seconds: 60.0,
        costs: BTreeMap::from([("unit:a".into(), 3.5), ("unit:b".into(), 0.5)]),
        at,
    });
    fill_recovery_and_check_tables(s, at);
}

fn fill_recovery_and_check_tables(s: &mut Snapshot, at: Timestamp) {
    s.reverts.push(Revert {
        culprit: "c1".into(),
        revert: "c2".into(),
        check_name: Some("unit:a".into()),
        reason: "broken-build".into(),
        at,
    });
    s.emergencies.push(Emergency {
        seq: 1,
        at,
        kind: "declare".into(),
        ticket: None,
        session: None,
    });
    s.check_areas.push(CheckArea {
        check_name: None,
        family: "unit".into(),
        area: "core".into(),
        runs: 900,
        failures: 0,
        checks: 4,
    });
    s.check_days.push(CheckDay {
        day: "2026-12-02".into(),
        check_name: "unit:a".into(),
        stage: "gate".into(),
        runs: 10,
        failures: 1,
        cpu_s: 35.0,
    });
    s.check_states.push(CheckState {
        check_name: "unit:b".into(),
        state: "off".into(),
        previous: "on".into(),
        at,
    });
    s.flakes.push(Flake {
        check_name: "unit:b".into(),
        commit_sha: "c1".into(),
        machine: "beta".into(),
        at,
    });
    s.explore.push(Explore {
        family: "fuzz".into(),
        day: "2026-12-02".into(),
        bugs: 0,
        instructions: 12.5,
    });
    s.manifests.push(Manifest {
        moment: "to".into(),
        commit_sha: "repo0".into(),
        path: "config.toml".into(),
        text: "[gate]\nseconds = 60\n".into(),
    });
}

#[test]
fn fixture_round_trips_through_write_and_read() {
    let path = common::temp_path("round-trip.db");
    let written = full_fixture().write(&path).unwrap();
    let tables = [
        written.machines.len(),
        written.machine_states.len(),
        written.outside_load.len(),
        written.tickets.len(),
        written.allocations.len(),
        written.edges.len(),
        written.claims.len(),
        written.commands.len(),
        written.failures.len(),
        written.builds.len(),
        written.tips.len(),
        written.tip_rounds.len(),
        written.tip_round_spans.len(),
        written.tip_costs.len(),
        written.regressions.len(),
        written.fix_outcomes.len(),
        written.reverts.len(),
        written.emergencies.len(),
        written.checks.len(),
        written.check_areas.len(),
        written.check_days.len(),
        written.check_states.len(),
        written.flakes.len(),
        written.explore.len(),
        written.manifests.len(),
    ];
    assert!(
        tables.iter().all(|n| *n > 0),
        "every table has a row: {tables:?}"
    );
    let read = Snapshot::open(&path).unwrap();
    assert_eq!(read, written);
}

#[test]
fn a_snapshot_of_another_schema_version_is_refused() {
    let path = common::temp_path("old-version.db");
    let mut b = FixtureBuilder::new();
    b.snapshot_mut().meta.schema_version = 0;
    b.write(&path).unwrap();
    let error = Snapshot::open(&path).unwrap_err();
    assert!(error.0.contains("schema version 0"), "{error}");
}
