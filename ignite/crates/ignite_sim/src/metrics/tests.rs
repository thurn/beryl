//! Metrics from hand-built logs whose answers are worked out by hand. Times are in hours.

use ignite_core::protocol::Class;

use super::report::number;
use super::*;
use crate::events::{
    ClaimEnd, CommandId, CommitId, DefectId, FiledKind, LogRow, Logged, SessionId, Stage, TicketId,
};
use crate::world::{CommandSpec, Verb};

fn h(hours: f64) -> SimTime {
    SimTime((hours * 3_600_000.0) as u64)
}

fn row(hours: f64, what: Logged) -> LogRow {
    LogRow { at: h(hours), what }
}

fn spec(verb: Verb, class: Class, ticket: Option<u32>, family: Option<&str>) -> CommandSpec {
    CommandSpec {
        id: CommandId(0),
        machine: MachineId(0),
        class,
        urgency: None,
        verb,
        family: family.map(str::to_owned),
        ticket: ticket.map(TicketId),
        session: None,
        tree: None,
        cores_asked: 1,
        cpu_s: 0.0,
        max_parallel: 1.0,
        shrinks: false,
        on_tip_reserve: false,
        resources: Vec::new(),
    }
}

/// A command that began running at `start` (after `queued_s` of waiting), finished at `end`.
fn command(start: f64, end: f64, queued_s: f64, cpu_s: f64, spec: CommandSpec) -> LogRow {
    row(
        end,
        Logged::CommandFinished {
            spec,
            started: h(start),
            queued_s,
            cpu_s,
        },
    )
}

fn landed(at: f64, ticket: u32, commit: u32) -> LogRow {
    row(
        at,
        Logged::Landed {
            ticket: TicketId(ticket),
            commit: CommitId(commit),
        },
    )
}

fn moved(at: f64, commit: u32) -> LogRow {
    row(
        at,
        Logged::MasterMoved {
            commit: CommitId(commit),
            pre_master_s: 0.0,
        },
    )
}

fn run(log: &[LogRow], hours: f64, facts: &Facts) -> Metrics {
    measure_with(log, h(0.0), h(hours), facts)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

#[test]
fn throughput_and_latency_as_the_patrol_measures() {
    let gate = |start, end, t| {
        command(
            start,
            end,
            0.0,
            0.0,
            spec(Verb::Land, Class::Land, Some(t), None),
        )
    };
    let log = vec![
        gate(1.0, 1.5, 1),
        landed(2.0, 1, 0),
        gate(2.0, 2.5, 2),
        landed(5.0, 2, 1),
        row(
            5.5,
            Logged::TicketFiled {
                ticket: TicketId(3),
                kind: FiledKind::Regression,
            },
        ),
        landed(6.0, 3, 2),
        moved(6.5, 1),
        // A product ticket whose gate started at 20 h and never landed.
        gate(20.0, 20.5, 4),
    ];
    let m = run(&log, 24.0, &Facts::default());
    close(
        m.get("throughput.product_tickets_landed_per_day").unwrap(),
        2.0,
    );
    close(m.get("throughput.tickets_landed_per_day").unwrap(), 3.0);
    close(
        m.get("throughput.product_tickets_master_per_day").unwrap(),
        2.0,
    );
    close(
        m.get("throughput.product_commits_promoted_per_hour")
            .unwrap(),
        2.0 / 24.0,
    );
    // Latencies 1 h and 3 h: the script's index `floor(p * n)` is 1 for both.
    close(m.get("latency.product_p50_hours").unwrap(), 3.0);
    close(m.get("latency.product_p90_hours").unwrap(), 3.0);
    close(m.get("latency.product_total_ticket_hours").unwrap(), 4.0);
    close(m.get("latency.unlanded_tickets").unwrap(), 1.0);
    close(m.get("latency.unlanded_ticket_hours").unwrap(), 4.0);
}

#[test]
fn lag_is_time_weighted_and_the_stall_is_the_longest() {
    // One commit waits 2 h, then another 1 h: integral 2 + 0.5 = 2.5 h-squared over 4 h... the
    // first: lag grows 0 to 2 h (area 2); the second: 0 to 1 h (area 0.5).
    let log = vec![
        landed(0.0, 1, 0),
        moved(2.0, 0),
        landed(2.5, 2, 1),
        moved(3.5, 1),
    ];
    let m = run(&log, 4.0, &Facts::default());
    close(m.get("master.lag_hours").unwrap(), 2.5 / 4.0);
    close(m.get("master.longest_stall_hours").unwrap(), 2.0);
    close(m.get("master.moves").unwrap(), 2.0);
}

#[test]
fn a_stall_continues_when_a_move_leaves_commits_waiting() {
    let log = vec![landed(0.0, 1, 0), landed(1.0, 2, 1), moved(3.0, 0)];
    let m = run(&log, 4.0, &Facts::default());
    // Commit 1 still waits at the move, so the stall restarts at 3 h and runs to the end: 1 h;
    // the first stall was 3 h.
    close(m.get("master.longest_stall_hours").unwrap(), 3.0);
}

#[test]
fn freezes_count_and_an_open_one_runs_to_the_end() {
    let log = vec![
        row(1.0, Logged::FreezeStarted),
        row(2.5, Logged::FreezeEnded),
        row(3.0, Logged::FreezeStarted),
    ];
    let m = run(&log, 4.0, &Facts::default());
    close(m.get("master.frozen_hours").unwrap(), 2.5);
    close(m.get("master.freezes").unwrap(), 2.0);
}

#[test]
fn defects_by_stage_and_escapes_on_master() {
    let d = |n| DefectId(n);
    let log = vec![
        landed(0.0, 1, 0),
        row(
            0.0,
            Logged::DefectIntroduced {
                defect: d(0),
                commit: CommitId(0),
            },
        ),
        row(
            0.0,
            Logged::DefectIntroduced {
                defect: d(1),
                commit: CommitId(0),
            },
        ),
        row(
            0.0,
            Logged::DefectIntroduced {
                defect: d(2),
                commit: CommitId(0),
            },
        ),
        row(
            0.5,
            Logged::DefectDetected {
                defect: d(0),
                stage: Stage::Gate,
            },
        ),
        // Defect 1 is found after the move, so it had reached `master`; defect 2 never is.
        moved(1.0, 0),
        row(
            2.0,
            Logged::DefectDetected {
                defect: d(1),
                stage: Stage::Post,
            },
        ),
        row(3.0, Logged::DefectFixed { defect: d(1) }),
    ];
    let m = run(&log, 4.0, &Facts::default());
    close(m.get("defects.introduced").unwrap(), 3.0);
    close(m.get("defects.detected.gate").unwrap(), 1.0);
    close(m.get("defects.detected.post").unwrap(), 1.0);
    close(m.get("defects.detected.tip").unwrap(), 0.0);
    close(m.get("defects.escaped").unwrap(), 2.0);
    // Defect 1: 1 h to 3 h (fixed); defect 2: 1 h to 4 h.
    close(m.get("defects.escaped_hours").unwrap(), 2.0 + 3.0);
    close(m.get("defects.undetected_at_end").unwrap(), 1.0);
}

#[test]
fn repair_hours_by_kind_and_cpu_by_class_and_stage() {
    let log = vec![
        row(
            0.0,
            Logged::TicketFiled {
                ticket: TicketId(9),
                kind: FiledKind::Regression,
            },
        ),
        row(
            1.0,
            Logged::Claimed {
                ticket: TicketId(9),
                session: SessionId(1),
                machine: MachineId(0),
            },
        ),
        command(
            1.5,
            2.5,
            0.0,
            7200.0,
            spec(Verb::Test, Class::Agent, Some(9), None),
        ),
        row(
            3.0,
            Logged::Released {
                ticket: TicketId(9),
                session: SessionId(1),
                how: ClaimEnd::Landed,
            },
        ),
        command(
            0.0,
            1.0,
            1800.0,
            3600.0,
            spec(Verb::Land, Class::Land, Some(1), None),
        ),
        command(
            0.0,
            1.0,
            0.0,
            1800.0,
            spec(Verb::Build, Class::Batch, None, None),
        ),
        row(
            3.5,
            Logged::RegressionFiled {
                check: "c".into(),
                culprit: None,
                ticket: TicketId(9),
            },
        ),
        row(
            3.6,
            Logged::Reverted {
                culprit: CommitId(0),
                revert: CommitId(1),
            },
        ),
    ];
    let facts = Facts {
        machine_cores: [(MachineId(0), 4.0)].into(),
        ..Facts::default()
    };
    let m = run(&log, 4.0, &facts);
    close(m.get("repair.worker_hours.regression").unwrap(), 2.0);
    close(m.get("repair.core_hours.regression").unwrap(), 2.0);
    close(m.get("repair.worker_hours.flaky").unwrap(), 0.0);
    close(m.get("repair.regressions_filed").unwrap(), 1.0);
    close(m.get("repair.reverts").unwrap(), 1.0);
    close(m.get("cpu.core_hours.class.agent").unwrap(), 2.0);
    close(m.get("cpu.core_hours.class.land").unwrap(), 1.0);
    close(m.get("cpu.core_hours.class.batch").unwrap(), 0.5);
    close(m.get("cpu.core_hours.stage.test").unwrap(), 2.0);
    close(m.get("cpu.core_hours.stage.gate").unwrap(), 1.0);
    close(m.get("cpu.core_hours.stage.build").unwrap(), 0.5);
    close(m.get("cpu.core_hours.verb.land").unwrap(), 1.0);
    close(m.get("cpu.queue_wait_hours.land").unwrap(), 0.5);
    // 3.5 core-hours on 4 cores over 4 hours.
    close(m.get("cpu.utilization.machine0").unwrap(), 3.5 / 16.0);
}

#[test]
fn tip_checks_split_at_the_master_move() {
    let tip = |end, cpu_s, family| {
        command(
            end - 0.1,
            end,
            0.0,
            cpu_s,
            spec(Verb::Tip, Class::Tip, None, family),
        )
    };
    let log = vec![
        landed(0.0, 1, 0),
        tip(1.0, 3600.0, Some("check")),
        moved(1.5, 0),
        tip(2.0, 1800.0, Some("check")),
        row(
            2.5,
            Logged::TipRoundEnded {
                machine: MachineId(0),
                commit: CommitId(0),
                passed: true,
            },
        ),
    ];
    let m = run(&log, 4.0, &Facts::default());
    close(m.get("cpu.core_hours.stage.tip_before").unwrap(), 1.0);
    close(m.get("cpu.core_hours.stage.tip_after").unwrap(), 0.5);
}

#[test]
fn worker_time_splits_into_thinking_commands_freeze_and_idle() {
    let log = vec![
        row(
            0.0,
            Logged::WorkerState {
                machine: MachineId(0),
                busy: 1,
                idle: 1,
            },
        ),
        row(
            0.0,
            Logged::Claimed {
                ticket: TicketId(1),
                session: SessionId(1),
                machine: MachineId(0),
            },
        ),
        // A command from 1 h to 2 h, which is the ticket's first gate; a freeze from 2 h to 3 h.
        command(
            1.0,
            2.0,
            0.0,
            0.0,
            spec(Verb::Land, Class::Land, Some(1), None),
        ),
        row(2.0, Logged::FreezeStarted),
        row(3.0, Logged::FreezeEnded),
        row(
            4.0,
            Logged::Released {
                ticket: TicketId(1),
                session: SessionId(1),
                how: ClaimEnd::Landed,
            },
        ),
    ];
    let m = run(&log, 4.0, &Facts::default());
    // The claim is 4 h and the idle worker 4 h: 8 h in all.
    close(m.get("workers.thinking_share").unwrap(), 2.0 / 8.0);
    close(m.get("workers.waiting_command_share").unwrap(), 1.0 / 8.0);
    close(m.get("workers.waiting_freeze_share").unwrap(), 1.0 / 8.0);
    close(m.get("workers.idle_share").unwrap(), 4.0 / 8.0);
}

#[test]
fn a_move_below_the_floor_marks_the_scenario() {
    let facts = Facts {
        floor_billions: 100.0,
        ..Facts::default()
    };
    let tip = |cpu_s| {
        command(
            0.9,
            1.0,
            0.0,
            cpu_s,
            spec(Verb::Tip, Class::Tip, None, Some("check")),
        )
    };
    let build = command(
        0.8,
        0.9,
        0.0,
        1000.0,
        spec(Verb::Build, Class::Tip, None, Some("check")),
    );
    let listing = command(
        0.8,
        0.9,
        0.0,
        1000.0,
        spec(Verb::Tip, Class::Tip, None, None),
    );
    // 10 CPU seconds is 170 billion instructions, enough; builds and listings count for nothing.
    let enough = vec![
        landed(0.0, 1, 0),
        build.clone(),
        listing.clone(),
        tip(10.0),
        moved(1.5, 0),
    ];
    close(run(&enough, 4.0, &facts).floor_met(), 1.0);
    let short = vec![landed(0.0, 1, 0), build, listing, tip(5.0), moved(1.5, 0)];
    let m = run(&short, 4.0, &facts);
    close(m.floor_met(), 0.0);
    let report = Report::new(
        h(0.0),
        h(4.0),
        &[
            ("low".into(), vec![m]),
            ("high".into(), vec![run(&enough, 4.0, &facts)]),
        ],
    );
    assert!(report.scenarios[0].below_floor && !report.scenarios[1].below_floor);
    let text = report.text();
    assert!(text.contains("low*") && !text.contains("high*"), "{text}");
    // Every table of the scenario carries the mark, the paired ones too.
    let headers: Vec<&str> = text.lines().filter(|l| l.starts_with("figure")).collect();
    assert!(headers.len() > 7);
    assert!(headers.iter().all(|l| l.contains("low*")), "{headers:?}");
}

#[test]
fn json_and_text_show_the_same_figures() {
    let log = vec![landed(0.0, 1, 0), moved(2.0, 0)];
    let a = run(&log, 4.0, &Facts::default());
    let mut other = a.clone();
    other.put("master.lag_hours", 7.0);
    let report = Report::new(
        h(0.0),
        h(4.0),
        &[
            ("a".into(), vec![a.clone(), a]),
            ("b".into(), vec![other.clone(), other]),
        ],
    );
    let json: serde_json::Value = serde_json::from_str(&report.json()).unwrap();
    let text = report.text();
    for scenario in json["scenarios"].as_array().unwrap() {
        for (name, spread) in scenario["figures"].as_object().unwrap() {
            let key = name.split_once('.').unwrap().1;
            let line = text
                .lines()
                .find(|l| {
                    l.starts_with(key) && l.contains(&number(spread["mean"].as_f64().unwrap()))
                })
                .unwrap_or_else(|| panic!("{name} missing in text"));
            assert!(line.contains(spread["unit"].as_str().unwrap()), "{line}");
        }
    }
    // Every section and the units appear.
    for section in [
        "throughput",
        "latency",
        "master",
        "defects",
        "repair",
        "cpu",
        "workers",
    ] {
        assert!(text.contains(&format!("\n{section}\n")), "{section}");
    }
}

#[test]
fn identical_logs_have_zero_paired_differences() {
    let log = vec![landed(0.0, 1, 0), moved(2.0, 0)];
    let m = run(&log, 4.0, &Facts::default());
    let report = Report::new(
        h(0.0),
        h(4.0),
        &[
            ("a".into(), vec![m.clone(), m.clone()]),
            ("b".into(), vec![m.clone(), m]),
        ],
    );
    assert_eq!(report.paired.len(), 1);
    for (name, spread) in &report.paired[0].figures {
        assert_eq!(
            (spread.mean, spread.p05, spread.p95),
            (0.0, 0.0, 0.0),
            "{name}"
        );
    }
}

#[test]
fn spread_is_the_mean_and_the_5th_to_95th_percentile() {
    let runs: Vec<Metrics> = (0..=20)
        .map(|i| {
            let mut m = Metrics::default();
            m.put("master.moves", f64::from(i));
            m
        })
        .collect();
    let s = &spread(&runs)["master.moves"];
    close(s.mean, 10.0);
    close(s.p05, 1.0);
    close(s.p95, 19.0);
}

#[test]
fn an_empty_run_still_reports_every_figure_of_the_design() {
    let facts = Facts {
        machine_cores: [(MachineId(0), 2.0)].into(),
        ..Facts::default()
    };
    let report = Report::new(h(0.0), h(1.0), &[("a".into(), vec![run(&[], 1.0, &facts)])]);
    let json: serde_json::Value = serde_json::from_str(&report.json()).unwrap();
    let figures = json["scenarios"][0]["figures"].as_object().unwrap();
    for name in [
        "throughput.product_tickets_master_per_day",
        "throughput.product_tickets_landed_per_day",
        "throughput.product_commits_promoted_per_hour",
        "throughput.tickets_landed_per_day",
        "latency.product_p50_hours",
        "latency.product_p90_hours",
        "latency.product_total_ticket_hours",
        "latency.unlanded_tickets",
        "latency.unlanded_ticket_hours",
        "master.lag_hours",
        "master.longest_stall_hours",
        "master.frozen_hours",
        "master.freezes",
        "master.floor_met",
        "defects.introduced",
        "defects.detected.gate",
        "defects.escaped",
        "defects.escaped_hours",
        "defects.undetected_at_end",
        "repair.worker_hours.regression",
        "repair.core_hours.master-mover",
        "repair.regressions_filed",
        "repair.reverts",
        "cpu.core_hours.class.land",
        "cpu.core_hours.verb.search",
        "cpu.core_hours.stage.every_n_hours",
        "cpu.utilization.machine0",
        "cpu.idle_core_hours",
        "cpu.queue_wait_hours.build",
        "workers.thinking_share",
        "workers.waiting_command_share",
        "workers.waiting_freeze_share",
        "workers.idle_share",
    ] {
        assert!(figures.contains_key(name), "{name}");
    }
}
