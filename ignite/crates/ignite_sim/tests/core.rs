//! Random streams, the event queue, simulated time, and a whole run of the stub parts.

mod common;

use ignite_sim::events::{Event, EventQueue, SessionId, TicketId};
use ignite_sim::fixture::FixtureBuilder;
use ignite_sim::rng::Rng;
use ignite_sim::scenario::Scenario;
use ignite_sim::sim;
use ignite_sim::time::SimTime;

fn draws(mut rng: Rng) -> Vec<u64> {
    (0..4).map(|_| rng.next_u64()).collect()
}

#[test]
fn streams_of_two_names_differ_and_are_stable_across_runs() {
    let gate = draws(Rng::stream(7, "gate"));
    let tip = draws(Rng::stream(7, "tip"));
    assert_ne!(gate, tip);
    assert_eq!(gate, draws(Rng::stream(7, "gate")));
    assert_ne!(gate, draws(Rng::stream(8, "gate")));
    // Pinned, so a change to the generator or the stream derivation shows here: it would change
    // every run's numbers.
    assert_eq!(Rng::new(0).next_u64(), 0xE220_A839_7B1D_CDAF);
    assert_eq!(gate[0], Rng::stream(7, "gate").next_u64());
}

#[test]
fn the_event_queue_pops_ties_in_scheduling_order() {
    let mut queue = EventQueue::new();
    queue.push(SimTime(20), Event::End);
    queue.push(SimTime(10), Event::TicketReady(TicketId(1)));
    queue.push(SimTime(10), Event::AgentWake(SessionId(2)));
    queue.push(SimTime(10), Event::UpkeepPass);
    queue.push(SimTime(5), Event::TicketReady(TicketId(9)));
    let order: Vec<_> = std::iter::from_fn(|| queue.pop()).collect();
    assert_eq!(
        order,
        [
            (SimTime(5), Event::TicketReady(TicketId(9))),
            (SimTime(10), Event::TicketReady(TicketId(1))),
            (SimTime(10), Event::AgentWake(SessionId(2))),
            (SimTime(10), Event::UpkeepPass),
            (SimTime(20), Event::End),
        ]
    );
}

#[test]
fn times_parse_offsets_and_print_in_pacific_time() {
    let t = SimTime::parse("2026-12-03T00:00:00-08:00").unwrap();
    assert_eq!(t, SimTime::parse("2026-12-03T08:00:00Z").unwrap());
    assert_eq!(t.pt(), "2026-12-03 00:00 PT");
    // Daylight time: UTC-7.
    assert_eq!(
        SimTime::parse("2026-07-01T19:30:00Z").unwrap().pt(),
        "2026-07-01 12:30 PT"
    );
}

#[test]
fn a_run_of_the_baseline_reaches_end_after_its_changes() {
    let snapshot = FixtureBuilder::new().machine("alpha", 8, 2).build();
    let scenario = Scenario::parse(
        r#"
        [[change]]
        at = "2026-12-04T00:00:00-08:00"
        set = { "tip.billions" = 10 }
        "#,
    )
    .unwrap();
    let outcome = sim::run(&snapshot, &scenario, 0).unwrap();
    // The change and the end, and upkeep's pass every simulated minute.
    assert!(outcome.events > 2);
    assert_eq!(
        outcome.started,
        SimTime::parse("2026-12-01T08:00:00Z").unwrap()
    );
    assert_eq!(outcome.ended, scenario.window().unwrap().1);
}

#[test]
fn the_command_runs_the_baseline_over_a_fixture_and_exits_0() {
    let path = common::temp_path("cli.db");
    FixtureBuilder::new()
        .machine("alpha", 8, 2)
        .write(&path)
        .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ignite-sim"))
        .arg("run")
        .arg(common::baseline())
        .arg("--snapshot")
        .arg(&path)
        .arg("--seed")
        .arg("0")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("to 2026-12-08 00:00 PT"), "{stdout}");
    assert!(
        stdout.contains("throughput") && stdout.contains("per day"),
        "{stdout}"
    );

    let json = std::process::Command::new(env!("CARGO_BIN_EXE_ignite-sim"))
        .arg("run")
        .arg(common::baseline())
        .arg(common::baseline())
        .args(["--json", "--seed", "0", "--snapshot"])
        .arg(&path)
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report["scenarios"].as_array().unwrap().len(), 2);
    assert_eq!(report["paired"].as_array().unwrap().len(), 1);

    // Extraction refuses a time that is not RFC 3339 before it opens anything.
    let refused = std::process::Command::new(env!("CARGO_BIN_EXE_ignite-sim"))
        .args([
            "extract",
            "--hub",
            "x.db",
            "--warmup-from",
            "a",
            "--from",
            "a",
            "--to",
            "b",
        ])
        .args(["--scenario", "x.toml", "--out", "y.db"])
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("not an RFC 3339 UTC time: a"), "{stderr}");
}
