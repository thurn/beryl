//! `ignite-sim run --explain builds` prints each product's fitted build costs.

mod common;

use ignite_sim::builds::Builds;
use ignite_sim::fixture::FixtureBuilder;
use ignite_sim::scenario::Scenario;
use ignite_sim::snapshot::Build;

#[test]
fn explain_prints_each_products_fit() {
    // Two cold builds of `p`, 900 CPU-s over 100 s each, and none warm.
    let mut fixture = FixtureBuilder::new().machine("m", 8, 2);
    for hour in [1.0, 2.0] {
        fixture = fixture.command(
            "m",
            "t",
            "s",
            "build",
            "agent",
            Some("p"),
            hour,
            (100.0, 900.0),
        );
    }
    let snap = fixture.snapshot_mut();
    for command in [1, 2] {
        snap.builds.push(Build {
            command,
            units: 10,
            rebuilt: 10,
            rebuilt_cpu_s: 900.0,
            total_cpu_s: 900.0,
        });
    }
    let path = common::temp_path("builds-explain.db");
    let snapshot = fixture.write(&path).unwrap();
    let line =
        "  p: a 0.0 s, k 0.00 s per landing, 0 samples (pooled fit), cold 900 s, 9.0 cores\n";
    let explained = Builds::new(&snapshot, &Scenario::default(), 0).explain();
    assert!(explained.contains(line), "{explained}");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ignite-sim"))
        .arg("run")
        .arg(common::baseline())
        .arg("--snapshot")
        .arg(&path)
        .args(["--seed", "0", "--explain", "builds"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(
        stdout.contains("seed 0:\nbuild costs"),
        "{stdout}"
    );
    assert!(stdout.contains(line), "{stdout}");
}
