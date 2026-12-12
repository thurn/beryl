//! Fast mode: a snapshot's checks become a few buckets per family, and a run reads them.

use ignite_sim::fixture::FixtureBuilder;
use ignite_sim::scenario::Scenario;
use ignite_sim::sim;
use ignite_sim::snapshot::buckets::{BUCKETS, Bucketed, bucket};

/// Twenty `unit` checks costing 1 to 20 billion instructions, and two `lint` checks.
fn fixture() -> FixtureBuilder {
    let mut b = FixtureBuilder::new().machine("alpha", 8, 2);
    for i in 1..=20 {
        b = b.check(&format!("unit-{i:02}"), "unit", f64::from(i));
    }
    b.check("lint-a", "lint", 1.0).check("lint-b", "lint", 2.0)
}

#[test]
fn a_large_family_becomes_buckets_that_cost_what_their_members_cost() {
    let mut snapshot = fixture().build();
    let done = bucket(&mut snapshot);
    assert_eq!(
        done,
        Bucketed {
            checks: 22,
            units: BUCKETS + 2
        }
    );
    let unit: Vec<_> = snapshot
        .checks
        .iter()
        .filter(|c| c.family == "unit")
        .collect();
    assert_eq!(unit.len(), BUCKETS);
    let total: f64 = unit.iter().filter_map(|c| c.median_cost).sum();
    assert!((total - 210.0).abs() < 1e-9);
    // The cheapest bucket holds the two cheapest checks: 20 checks cut into 8 by count.
    assert_eq!(unit[0].name, "unit#bucket-0-0");
    assert_eq!(unit[0].median_cost, Some(3.0));
    // A family no larger than the bucket count keeps its checks and their names.
    let lint: Vec<_> = snapshot
        .checks
        .iter()
        .filter(|c| c.family == "lint")
        .collect();
    assert_eq!(
        lint.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["lint-a", "lint-b"]
    );
}

#[test]
fn records_and_failures_of_members_become_their_buckets() {
    let mut snapshot = fixture()
        .record("unit-01", "core", 10, 1)
        .record("unit-02", "core", 20, 0)
        .defect(7, "unit-01", false, None)
        .defect(7, "unit-02", false, None)
        .defect(8, "unit-20", true, None)
        .build();
    bucket(&mut snapshot);
    let areas: Vec<_> = snapshot
        .check_areas
        .iter()
        .filter(|a| a.check_name.is_some())
        .collect();
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].check_name.as_deref(), Some("unit#bucket-0-0"));
    // A bucket runs as often as its members on average, and fails whenever one of them fails.
    assert_eq!((areas[0].runs, areas[0].failures), (15, 1));
    // Two members failing in one command are one failure of their bucket.
    let failures: Vec<_> = snapshot
        .failures
        .iter()
        .map(|f| (f.command, f.check_name.as_str()))
        .collect();
    assert_eq!(failures, [(7, "unit#bucket-0-0"), (8, "unit#bucket-0-7")]);
}

#[test]
fn a_bucketed_snapshot_runs_to_its_end() {
    let mut snapshot = fixture().record("unit-03", "core", 5, 1).build();
    bucket(&mut snapshot);
    let scenario = Scenario::parse("").unwrap();
    let outcome = sim::run(&snapshot, &scenario, 0).unwrap();
    assert_eq!(outcome.ended, scenario.window().unwrap().1);
}
