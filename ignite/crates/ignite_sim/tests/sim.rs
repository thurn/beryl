//! Whole runs of the simulator over small fixtures, through the library and the command.
// Counts the runs compute are whole numbers, exact in `f64`.
#![allow(clippy::float_cmp)]

mod common;

use ignite_core::time::Timestamp;
use ignite_sim::events::{LogRow, Logged};
use ignite_sim::fixture::FixtureBuilder;
use ignite_sim::metrics;
use ignite_sim::scenario::Scenario;
use ignite_sim::sim::batch::{self, Ablation, Named};
use ignite_sim::sim::{self, validate};
use ignite_sim::snapshot::{Command, Manifest, Snapshot, Tip, TipRound};
use ignite_sim::time::SimTime;

/// Two machines (`beta` verifies tips) and five product tickets in area `core`, each claimed at
/// hour 0 with one `land` gate half an hour in. With `defects`, T1's first gate failed `unit:a`
/// and its second, an hour later, passed: a defect the gate catches. T2 brought a regression of
/// `slow:a`, which runs only in tip rounds, and T3 one of `doc:a`, whose family is off: one the
/// tip catches and one that escapes. Without, each gate is recorded as taking the two CPU
/// seconds the run's gate of `unit:a` takes, so that history and the run agree. Every check costs a fixed number of billions of
/// instructions (17 a CPU second) and reads `core`.
fn fixture(defects: bool) -> FixtureBuilder {
    let mut b = FixtureBuilder::new()
        .machine("alpha", 8, 2)
        .machine("beta", 8, 1)
        .check("unit:a", "unit", 34.0)
        .check("slow:a", "slow", 340.0)
        .check("doc:a", "doc", 17.0)
        .record("unit:a", "core", 10, 1)
        .record("slow:a", "core", 10, 1)
        .record("doc:a", "core", 10, 1);
    let gate_s = if defects { 60.0 } else { 2.0 };
    for (i, t) in ["T1", "T2", "T3", "T4", "T5"].iter().enumerate() {
        let session = format!("s{}", i + 1);
        let machine = if i % 2 == 0 { "alpha" } else { "beta" };
        b = b
            .ticket(t, true, &["core"])
            .claim(t, &session, machine, (0.0, 2.0), "landed")
            .command(
                machine,
                t,
                &session,
                "land",
                "land",
                None,
                0.5,
                (gate_s, gate_s),
            );
        if i == 0 && defects {
            b = b.command(
                machine,
                t,
                &session,
                "land",
                "land",
                None,
                1.5,
                (60.0, 60.0),
            );
        }
    }
    if defects {
        b = b
            .defect(1, "unit:a", false, None)
            .regression("slow:a", "RS", "c2", "c1", 3.0)
            .regression("doc:a", "RD", "c3", "c2", 3.0);
    }
    let before = b.at(-1.0);
    let s = b.snapshot_mut();
    let family = |name: &str| {
        format!(
            "[family.{name}]\nkind = \"regression\"\nadapter = \"jsonl\"\nplatforms = \"any\"\n\
             list = \"list\"\nrun = \"run {{checks}}\"\ninputs = [\"core\"]\n"
        )
    };
    s.manifests.push(Manifest {
        moment: "to".to_owned(),
        commit_sha: "repo0".to_owned(),
        path: "checks/all.toml".to_owned(),
        text: ["unit", "slow", "doc"].map(family).join("\n"),
    });
    if defects {
        s.regressions[0].culprit_ticket = Some("T2".to_owned());
        s.regressions[1].culprit_ticket = Some("T3".to_owned());
    }
    // A round before the warm-up makes `beta` a tip machine.
    s.tip_rounds.push(TipRound {
        id: 0,
        commit_sha: "c0".to_owned(),
        machine: "beta".to_owned(),
        at: before,
        wall_s: 600.0,
        ran: 3,
        cached: 0,
        checks_s: 60.0,
        listing_s: 0.0,
        building_s: 0.0,
        waiting_s: 0.0,
    });
    b
}

/// One measured day from the warm-up's start, with tickets as history had them, `unit` at every
/// gate, `slow` only in tip rounds and `doc` off.
const SCENARIO: &str = r#"
[sim]
seeds = 1
supply = "historical"
from = "2026-12-01T00:00:00-08:00"
to = "2026-12-02T00:00:00-08:00"

[stage]
unit = "gate"
slow = "tip"
doc = "off"
"#;

fn scenario() -> Scenario {
    Scenario::parse(SCENARIO).unwrap()
}

#[test]
fn a_fixture_run_catches_one_defect_at_the_gate_one_at_the_tip_and_lets_one_escape() {
    let snapshot = fixture(true).build();
    let m = batch::measure_one(&snapshot, &scenario(), 0).unwrap();
    let get = |name: &str| m.get(name).unwrap();
    // T1's defect never lands; T2's and T3's do.
    assert_eq!(get("defects.introduced"), 2.0);
    assert_eq!(get("defects.detected.gate"), 1.0);
    assert_eq!(get("defects.detected.tip"), 1.0);
    assert_eq!(get("defects.escaped"), 1.0);
    // Five tickets in one day, and the regression ticket the tip round filed for `slow:a`.
    assert_eq!(get("throughput.product_tickets_landed_per_day"), 5.0);
    assert_eq!(get("throughput.tickets_landed_per_day"), 6.0);
    assert_eq!(get("repair.regressions_filed"), 1.0);
    // A gate runs `unit:a` alone, 34 billion instructions, two CPU seconds: the middle landing
    // took two seconds. T1's took its two gates and the hour between them less the first gate's
    // recorded minute: 2 s + 59 min + 2 s.
    assert!((get("latency.product_p50_hours") - 2.0 / 3600.0).abs() < 1e-9);
    assert!((get("latency.product_p90_hours") - 3544.0 / 3600.0).abs() < 1e-9);
    // T3's defect is on `master` from its first move, a little after 01:00, to the day's end.
    assert!((get("defects.escaped_hours") - 23.0).abs() < 0.01);
}

#[test]
fn two_runs_with_the_same_seed_give_byte_identical_json() {
    let snapshot = fixture(true).build();
    let runs = || {
        let named = [Named {
            name: "base".to_owned(),
            scenario: scenario(),
        }];
        let (from, to) = scenario().window().unwrap();
        metrics::Report::new(
            from,
            to,
            &batch::run_all(&snapshot, &named, Some(3), 2).unwrap(),
        )
        .json()
    };
    assert_eq!(runs(), runs());
    let log = |seed| format!("{:?}", sim::run(&snapshot, &scenario(), seed).unwrap().log);
    assert_eq!(log(5), log(5));
}

#[test]
fn deleting_the_only_detectors_family_lets_one_more_defect_escape() {
    let snapshot = fixture(true).build();
    let named = batch::ablations(&snapshot, &scenario(), &Ablation::Families);
    let columns: Vec<&str> = named.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(columns, ["base", "-doc", "-slow", "-unit"]);
    let runs = batch::run_all(&snapshot, &named, None, 4).unwrap();
    let escaped = |i: usize| runs[i].1[0].get("defects.escaped").unwrap();
    assert_eq!(escaped(0), 1.0);
    assert_eq!(
        escaped(2),
        2.0,
        "slow:a is the only detector of T2's defect"
    );
    assert_eq!(escaped(1), 1.0, "doc is off already");
}

/// Writes what `log` shows into `snapshot` as history, in rows the run does not read: commands
/// with no session (so no claim replays them) other than the gates, which the fixture records
/// already, tip rounds of a machine that is already a tip
/// machine, and the tips' first sightings and moves of `master`.
fn as_history(snapshot: &mut Snapshot, log: &[LogRow]) {
    let warmup = snapshot.meta.warmup_from;
    let start = SimTime::from_timestamp(warmup);
    let stamp = |t: SimTime| -> Timestamp { warmup.plus_seconds(t.secs_since(start)) };
    let machines: Vec<String> = snapshot.machines.iter().map(|m| m.name.clone()).collect();
    let mut landed = Vec::new();
    for row in log {
        match &row.what {
            Logged::CommandFinished {
                spec,
                started,
                queued_s,
                cpu_s,
            } if spec.class.as_str() != "land" => {
                let id = snapshot.commands.len() as i64 + 100;
                snapshot.commands.push(Command {
                    id,
                    machine: machines[spec.machine.0 as usize].clone(),
                    ticket: None,
                    session: None,
                    tree: None,
                    verb: format!("{:?}", spec.verb).to_lowercase(),
                    class: spec.class.as_str().to_owned(),
                    family: None,
                    started: stamp(*started),
                    queued_s: *queued_s,
                    wall_s: row.at.secs_since(*started),
                    cpu_s: *cpu_s,
                    instructions: None,
                    peak_mb: 0,
                    outcome: Some("pass".to_owned()),
                    commit_sha: None,
                });
            }
            Logged::Landed { commit, .. } => landed.push((commit.0, row.at, None)),
            Logged::MasterMoved { commit, .. } => {
                for tip in landed.iter_mut().filter(|t| t.0 <= commit.0) {
                    tip.2.get_or_insert(row.at);
                }
            }
            _ => {}
        }
    }
    let (from, to) = scenario().window().unwrap();
    for (i, round) in validate::tip_rounds(log, from, to).into_iter().enumerate() {
        snapshot.tip_rounds.push(TipRound {
            id: i as i64 + 1,
            commit_sha: format!("r{i}"),
            machine: machines[round.machine.0 as usize].clone(),
            at: stamp(SimTime(from.0 + 1)),
            wall_s: round.minutes * 60.0,
            ran: 1,
            cached: 0,
            checks_s: round.checks_s,
            listing_s: 0.0,
            building_s: 0.0,
            waiting_s: 0.0,
        });
    }
    for (commit, seen, verified) in landed {
        snapshot.tips.push(Tip {
            commit_sha: format!("c{commit}"),
            seen: stamp(seen),
            verified: verified.map(stamp),
            state: "passed".to_owned(),
        });
    }
}

#[test]
fn validate_puts_every_row_within_tolerance_when_history_is_the_simulation() {
    let mut snapshot = fixture(false).build();
    let scenario = scenario();
    let log = sim::run(&snapshot, &scenario, 0).unwrap().log;
    assert!(
        log.iter()
            .any(|r| matches!(r.what, Logged::MasterMoved { .. }))
    );
    as_history(&mut snapshot, &log);
    // The rows added are ones the run does not read: it is the same run.
    assert_eq!(
        format!("{:?}", sim::run(&snapshot, &scenario, 0).unwrap().log),
        format!("{log:?}")
    );
    let (text, rows) = validate::validate(&snapshot, &scenario, &[0]).unwrap();
    for row in &rows {
        assert!(row.within, "{text}");
    }
    assert!(text.contains("17 of 17 rows within tolerance"), "{text}");
    assert!(text.contains("gates of landings     5 of 5"), "{text}");
}

#[test]
fn the_command_runs_sweeps_ablates_and_validates_a_fixture() {
    let dir = common::temp_path("sim-cli");
    std::fs::create_dir_all(&dir).unwrap();
    let snapshot = dir.join("fixture.db");
    let _ = std::fs::remove_file(&snapshot);
    fixture(true).write(&snapshot).unwrap();
    std::fs::write(dir.join("base.toml"), SCENARIO).unwrap();
    std::fs::write(
        dir.join("sweep.toml"),
        "base = \"base.toml\"\n[[axis]]\nkey = \"land.report\"\nvalues = [\"first\", \"all\"]\n",
    )
    .unwrap();
    let command = |args: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_ignite-sim"))
            .args(args)
            .arg("--snapshot")
            .arg(&snapshot)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "{args:?}: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        stdout
    };
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();

    let json: serde_json::Value = serde_json::from_str(&command(&[
        "sweep",
        &path("sweep.toml"),
        "--json",
        "--jobs",
        "2",
    ]))
    .unwrap();
    assert_eq!(json["scenarios"].as_array().unwrap().len(), 2, "{json}");

    let text = command(&["ablate", &path("base.toml"), "--families", "--jobs", "4"]);
    assert!(text.contains("-slow") && text.contains("-unit"), "{text}");
    let text = command(&["ablate", &path("base.toml"), "--checks", "s*"]);
    assert!(
        text.contains("-slow:a") && !text.contains("-unit"),
        "{text}"
    );

    let text = command(&["run", &path("base.toml"), "--seeds", "2"]);
    assert!(text.contains("throughput"), "{text}");

    let text = command(&["validate", &path("base.toml")]);
    assert!(text.contains("rows within tolerance"), "{text}");
    assert!(text.contains("selection fidelity"), "{text}");
}

#[test]
fn a_snapshot_regression_tickets_claims_report_as_regression_repair() {
    use ignite_sim::events::{ClaimEnd, CommitId, MachineId, SessionId, TicketId};
    let mut b = FixtureBuilder::new()
        .machine("alpha", 4, 1)
        .ticket("P1", true, &["core"])
        .ticket("R1", false, &["core"]);
    b.snapshot_mut().tickets[1].labels = vec!["regression".to_owned()];
    let snapshot = b.build();
    let scenario = Scenario::default();
    let facts = batch::facts(&snapshot, &scenario);
    assert_eq!(facts.repair_kind[&TicketId(1)], "regression");
    assert!(!facts.repair_kind.contains_key(&TicketId(0)));

    let at = |hours: f64| SimTime((hours * 3_600_000.0) as u64);
    let log = vec![
        LogRow {
            at: at(1.0),
            what: Logged::Claimed {
                ticket: TicketId(1),
                session: SessionId(1),
                machine: MachineId(0),
            },
        },
        LogRow {
            at: at(3.0),
            what: Logged::Released {
                ticket: TicketId(1),
                session: SessionId(1),
                how: ClaimEnd::Landed,
            },
        },
    ];
    let m = metrics::measure_with(&log, at(0.0), at(4.0), &facts);
    assert!((m.get("repair.worker_hours.regression").unwrap() - 2.0).abs() < 1e-9);
    assert_eq!(m.get("repair.worker_hours.other").unwrap(), 0.0);

    // A redo: the landing of P1 is reverted, and its next claim is the redo.
    let log = vec![
        LogRow {
            at: at(0.5),
            what: Logged::Landed {
                ticket: TicketId(0),
                commit: CommitId(0),
            },
        },
        LogRow {
            at: at(1.0),
            what: Logged::Reverted {
                culprit: CommitId(0),
                revert: CommitId(1),
            },
        },
        LogRow {
            at: at(1.5),
            what: Logged::Claimed {
                ticket: TicketId(0),
                session: SessionId(2),
                machine: MachineId(0),
            },
        },
        LogRow {
            at: at(2.5),
            what: Logged::Released {
                ticket: TicketId(0),
                session: SessionId(2),
                how: ClaimEnd::Landed,
            },
        },
    ];
    let m = metrics::measure_with(&log, at(0.0), at(4.0), &facts);
    assert!((m.get("repair.worker_hours.revert-redo").unwrap() - 1.0).abs() < 1e-9);
}

#[test]
fn a_recorded_gate_the_run_never_ran_counts_against_fidelity() {
    let b = FixtureBuilder::new()
        .machine("alpha", 4, 1)
        .ticket("T1", true, &["core"])
        .claim("T1", "s1", "alpha", (0.0, 2.0), "landed")
        .command(
            "alpha",
            "T1",
            "s1",
            "land",
            "land",
            None,
            1.0,
            (60.0, 120.0),
        );
    let snapshot = b.build();
    let (from, to) = (
        SimTime::from_timestamp(snapshot.meta.warmup_from),
        SimTime::from_timestamp(snapshot.meta.warmup_from)
            + ignite_sim::time::Span::seconds(7200 * 4),
    );
    let text = validate::fidelity(&snapshot, &[], from, to);
    assert!(
        text.contains("gates of landings     0 of 1 (0.000%) OUT"),
        "{text}"
    );
}

#[test]
fn the_default_snapshot_is_the_newest_sqlite_file() {
    let dir = ignite_core::test_files::temp_dir().join("newest-snapshot");
    std::fs::create_dir_all(&dir).unwrap();
    let snap = dir.join("a.db");
    FixtureBuilder::new()
        .machine("alpha", 4, 1)
        .write(&snap)
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(dir.join("notes.txt"), "not a snapshot").unwrap();
    assert_eq!(batch::newest_in(&dir).unwrap(), snap);
    std::fs::remove_dir_all(&dir).unwrap();
}
