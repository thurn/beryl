use super::*;
use crate::hub::{self, checks, results};
use ignite_core::ids::{CheckName, InputHash, MachineId, RecordId};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{NewResult, ResultCost, ResultKey};

fn at(day: u32) -> Timestamp {
    format!("2026-11-{day:02}T12:00:00.000Z").parse().unwrap()
}

/// A result of `check` on inputs numbered `hash`, run on machine `m-<machine>`.
fn result(
    check: &str,
    hash: char,
    machine: u8,
    outcome: Outcome,
    stage: Option<RunStage>,
) -> NewResult {
    NewResult {
        key: ResultKey {
            check: CheckName::new(check).unwrap(),
            hash: InputHash::new(hash.to_string().repeat(64)).unwrap(),
            platform: None,
        },
        outcome,
        machine: MachineId::new(format!("m-{machine}")).unwrap(),
        record: RecordId(1),
        output: None,
        cost: ResultCost {
            cpu_ms: 1_500,
            ..ResultCost::default()
        },
        areas: Vec::new(),
        stage,
    }
}

fn store(conn: &mut Connection, day: u32, results: &[NewResult]) {
    for result in results {
        checks::register(conn, result.key.check.as_str()).unwrap();
    }
    results::store(conn, results, at(day)).unwrap();
}

fn runs(stage: Option<RunStage>, runs: u64, failures: u64, cpu_s: f64) -> StageRuns {
    StageRuns {
        stage,
        runs,
        failures,
        cpu_s,
    }
}

#[test]
fn each_stored_result_counts_once_in_its_stage_and_a_batch_sent_twice_does_not() {
    let mut conn = hub::open_in_memory().unwrap();
    let gate = Some(RunStage::Gate);
    let batch = [
        result("rust:a", '1', 1, Outcome::Pass, gate),
        result("rust:a", '2', 1, Outcome::Fail, gate),
        // From a daemon built before it sent the stage.
        result("rust:a", '3', 1, Outcome::Pass, None),
        // Never stored, so never counted.
        result("rust:a", '4', 1, Outcome::Incomplete, gate),
    ];
    store(&mut conn, 1, &batch);
    store(&mut conn, 1, &batch);
    // The same failure run again on the same machine (`--rerun`) has a record of its own.
    let mut rerun = result("rust:a", '2', 1, Outcome::Fail, Some(RunStage::TipBefore));
    rerun.record = RecordId(2);
    store(&mut conn, 1, &[rerun]);
    // The same inputs on another machine are another run.
    store(
        &mut conn,
        1,
        &[result(
            "rust:a",
            '1',
            2,
            Outcome::Pass,
            Some(RunStage::Agent),
        )],
    );

    let checks = by_check(&conn, "rust", "2026-11-01").unwrap();
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].check, "rust:a");
    assert_eq!(
        checks[0].stages,
        vec![
            runs(gate, 2, 1, 3.0),
            runs(Some(RunStage::TipBefore), 1, 1, 1.5),
            runs(Some(RunStage::Agent), 1, 0, 1.5),
            runs(None, 1, 0, 1.5),
        ]
    );
}

#[test]
fn a_check_counts_under_the_strictest_stage_it_ran_in_during_the_window() {
    let mut conn = hub::open_in_memory().unwrap();
    store(
        &mut conn,
        1,
        // Before the window: `rust:old` counts as not run.
        &[result(
            "rust:old",
            '1',
            1,
            Outcome::Pass,
            Some(RunStage::Gate),
        )],
    );
    store(
        &mut conn,
        3,
        &[
            result("rust:gated", '1', 1, Outcome::Pass, Some(RunStage::Agent)),
            result("rust:gated", '2', 1, Outcome::Pass, Some(RunStage::Gate)),
            result("rust:after", '1', 1, Outcome::Pass, Some(RunStage::Other)),
            result(
                "rust:after",
                '2',
                1,
                Outcome::Fail,
                Some(RunStage::TipAfter),
            ),
            result("rust:before", '1', 1, Outcome::Pass, None),
            result(
                "rust:before",
                '2',
                1,
                Outcome::Pass,
                Some(RunStage::TipBefore),
            ),
            result("rust:unknown", '1', 1, Outcome::Pass, None),
            result("ui:shot", '1', 1, Outcome::Pass, Some(RunStage::Agent)),
        ],
    );
    checks::register(&conn, "rust:idle").unwrap();
    checks::set_state(&conn, "rust:off", CheckState::Off).unwrap();

    let families = by_family(&conn, "2026-11-02").unwrap();

    let mut rust = FamilyStages {
        family: "rust".to_owned(),
        unknown: 1,
        not_run: 2,
        off: 1,
        ..FamilyStages::default()
    };
    rust.stages = [1, 1, 1, 0, 0];
    let mut ui = FamilyStages {
        family: "ui".to_owned(),
        ..FamilyStages::default()
    };
    ui.stages = [0, 0, 0, 1, 0];
    assert_eq!(families, vec![rust, ui]);
    assert_eq!(families[0].count(RunStage::TipAfter), 1);

    let after = by_check(&conn, "rust", "2026-11-02").unwrap();
    let after = after.iter().find(|c| c.check == "rust:after").unwrap();
    assert_eq!(
        after.stages,
        vec![
            runs(Some(RunStage::TipAfter), 1, 1, 1.5),
            runs(Some(RunStage::Other), 1, 0, 1.5),
        ]
    );
}

#[test]
fn rows_older_than_35_days_are_pruned() {
    let mut conn = hub::open_in_memory().unwrap();
    store(
        &mut conn,
        1,
        &[result(
            "rust:a",
            '1',
            1,
            Outcome::Pass,
            Some(RunStage::Gate),
        )],
    );
    store(
        &mut conn,
        2,
        &[result(
            "rust:a",
            '2',
            1,
            Outcome::Pass,
            Some(RunStage::Gate),
        )],
    );
    // 35 days after 2026-11-01 at noon is 2026-12-06 at noon.
    let now: Timestamp = "2026-12-06T13:00:00.000Z".parse().unwrap();
    assert_eq!(prune(&conn, now).unwrap(), 0);
    let now: Timestamp = "2026-12-07T13:00:00.000Z".parse().unwrap();
    assert_eq!(prune(&conn, now).unwrap(), 1);
    let left = by_check(&conn, "rust", "2026-10-01").unwrap();
    assert_eq!(left[0].stages, vec![runs(Some(RunStage::Gate), 1, 0, 1.5)]);
}
