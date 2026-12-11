//! Latent defects: building them from history, detection under deletes and replacements, flakes,
//! and their life on `staging`.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::protocol::Outcome;
use ignite_sim::defects::{Defect, Defects, Kind, Origin, Subject};
use ignite_sim::events::{CommitId, DefectId, Effects, Event, Logged, Part, Stage, TicketId};
use ignite_sim::fixture::FixtureBuilder;
use ignite_sim::rng::Rng;
use ignite_sim::scenario::Scenario;
use ignite_sim::snapshot::{CheckDay, FixOutcome, Flake, Snapshot};
use ignite_sim::state::{Landing, OpenRegression, SimCommit, State};
use ignite_sim::time::SimTime;

const T1: TicketId = TicketId(0);
const T2: TicketId = TicketId(1);
const R1: TicketId = TicketId(2);

/// T1 fails family `alpha` at one gate (two checks, plus a `beta` flake) and passes the next.
/// T3 fails `alpha` twice and passes the third time. T2 is the culprit of regression ticket R1,
/// which holds `beta-1` and `beta-2`, and tip verification at its first bad commit also failed
/// `gamma-1` (and flaked `gamma-2`). R2 is a regression of `gamma-2` with no culprit, first
/// seen at hour 5.
fn history() -> FixtureBuilder {
    let mut b = FixtureBuilder::new()
        .machine("m", 8, 2)
        .ticket("T1", true, &["core"])
        .ticket("T2", true, &["core"])
        .ticket("R1", false, &["core"])
        .ticket("T3", true, &["core"])
        .check("alpha-1", "alpha", 1.0)
        .check("alpha-2", "alpha", 1.0)
        .check("beta-1", "beta", 1.0)
        .check("beta-2", "beta", 1.0)
        .check("gamma-1", "gamma", 1.0)
        .check("gamma-2", "gamma", 1.0)
        .command("m", "T1", "s1", "land", "land", None, 1.0, (60.0, 60.0))
        .command("m", "T1", "s1", "land", "land", None, 2.0, (60.0, 60.0))
        .command("m", "T3", "s3", "land", "land", None, 1.0, (60.0, 60.0))
        .command("m", "T3", "s3", "land", "land", None, 2.0, (60.0, 60.0))
        .command("m", "T3", "s3", "land", "land", None, 3.0, (60.0, 60.0))
        .command("m", "T2", "s2", "tip", "tip", None, 4.0, (60.0, 60.0))
        .defect(1, "alpha-1", false, None)
        .defect(1, "alpha-2", false, None)
        .defect(1, "beta-1", true, None)
        .defect(3, "alpha-1", false, None)
        .defect(4, "alpha-2", false, None)
        .defect(6, "gamma-1", false, None)
        .defect(6, "gamma-2", true, None)
        .regression("beta-1", "R1", "bad1", "good1", 4.0)
        .regression("beta-2", "R1", "bad1", "good1", 4.0)
        .regression("gamma-2", "R2", "bad2", "good2", 6.0)
        .tip("bad2", 5.0, None, "failed");
    let at = b.at(7.0);
    let s = b.snapshot_mut();
    s.commands[5].commit_sha = Some("bad1".to_owned());
    s.regressions[0].culprit_ticket = Some("T2".to_owned());
    s.regressions[1].culprit_ticket = Some("T2".to_owned());
    let outcome = |check: &str, ticket: &str, outcome: &str, source: &str| FixOutcome {
        check_name: check.to_owned(),
        ticket: ticket.to_owned(),
        at,
        outcome: outcome.to_owned(),
        source: source.to_owned(),
        first_bad: None,
        fixing_commit: None,
    };
    // Ten product outcomes in `alpha`, so its gate defects are product without a draw from the
    // pooled shares.
    for _ in 0..10 {
        s.fix_outcomes
            .push(outcome("alpha-1", "FL", "product", "flaky"));
    }
    s.fix_outcomes
        .push(outcome("beta-1", "R1", "test-only", "regression"));
    s.fix_outcomes
        .push(outcome("gamma-2", "R2", "none", "regression"));
    b
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn detectors(defects: &Defects, id: u32) -> BTreeSet<String> {
    defects
        .get(DefectId(id))
        .detectors
        .keys()
        .cloned()
        .collect()
}

fn commit(id: u32, landing: Landing, at: SimTime) -> SimCommit {
    SimCommit {
        id: CommitId(id),
        landing,
        areas: Vec::new(),
        files: Vec::new(),
        defects: Vec::new(),
        at,
    }
}

fn land(id: u32, ticket: TicketId, at: SimTime) -> SimCommit {
    commit(
        id,
        Landing::Ticket {
            ticket,
            replayed: false,
        },
        at,
    )
}

fn step(defects: &mut Defects, now: SimTime, state: &mut State) -> Vec<Logged> {
    let mut fx = Effects::default();
    defects.handle(now, &Event::UpkeepPass, state, &mut fx);
    fx.log.into_iter().map(|r| r.what).collect()
}

#[test]
fn a_gate_failure_followed_by_a_pass_yields_one_defect_of_that_familys_failed_checks() {
    let snapshot = history().build();
    let defects = Defects::new(&snapshot, &Scenario::default(), 0);
    let gate: Vec<_> = defects
        .all()
        .iter()
        .filter(|d| d.origin == Origin::Gate)
        .collect();
    // T1's first gate, and T3's second (its first gate's next gate failed `alpha` again).
    assert_eq!(gate.len(), 2);
    assert_eq!(gate[0].landing, Some(T1));
    assert_eq!(
        detectors(&defects, gate[0].id.0),
        names(&["alpha-1", "alpha-2"])
    );
    assert_eq!(gate[0].family, "alpha");
    assert_eq!(gate[0].kind, Kind::Product);
    assert_eq!(gate[1].landing, Some(TicketId(3)));
    assert_eq!(detectors(&defects, gate[1].id.0), names(&["alpha-2"]));
}

#[test]
fn a_regression_with_a_culprit_yields_a_defect_with_its_co_failing_checks() {
    let b = history();
    let appears = SimTime::from_timestamp(b.at(5.0));
    let defects = Defects::new(&b.build(), &Scenario::default(), 0);
    let tip = defects
        .all()
        .iter()
        .find(|d| d.origin == Origin::Tip)
        .unwrap();
    assert_eq!(tip.landing, Some(T2));
    assert_eq!(tip.fixed_by, Some(R1));
    assert_eq!(tip.kind, Kind::TestOnly);
    assert_eq!(tip.family, "beta");
    assert_eq!(
        detectors(&defects, tip.id.0),
        names(&["beta-1", "beta-2", "gamma-1"])
    );
    let outside = defects
        .all()
        .iter()
        .find(|d| d.origin == Origin::Outside)
        .unwrap();
    assert_eq!(outside.landing, None);
    assert_eq!(outside.appears, Some(appears));
    assert_eq!(outside.kind, Kind::None);
    assert_eq!(detectors(&defects, outside.id.0), names(&["gamma-2"]));
}

#[test]
fn a_tip_defect_lands_with_its_culprit_is_detected_and_is_fixed_by_its_regression_ticket() {
    let b = history();
    let (t1, t2) = (
        SimTime::from_timestamp(b.at(10.0)),
        SimTime::from_timestamp(b.at(11.0)),
    );
    let snapshot = b.build();
    let mut defects = Defects::new(&snapshot, &Scenario::default(), 0);
    let id = defects
        .all()
        .iter()
        .find(|d| d.origin == Origin::Tip)
        .unwrap()
        .id;
    let mut state = State::new(Scenario::default());
    state.staging.push(land(0, T2, t1));
    let logged = step(&mut defects, t1, &mut state);
    assert!(logged.contains(&Logged::DefectIntroduced {
        defect: id,
        commit: CommitId(0)
    }));
    // The outside defect, due at hour 5, joins the same commit.
    assert_eq!(state.staging[0].defects, vec![id, DefectId(id.0 + 1)]);

    let mut fx = Effects::default();
    let subject = Subject::Commit(CommitId(0));
    assert!(defects.run(t1, Stage::Tip, subject, "gamma-1", &state, &mut fx));
    assert!(!defects.run(t1, Stage::Tip, subject, "alpha-1", &state, &mut fx));
    assert!(defects.run(t1, Stage::Tip, subject, "beta-1", &state, &mut fx));
    // Only the first detection is logged.
    let detected: Vec<_> = fx.log.iter().map(|r| r.what.clone()).collect();
    assert_eq!(
        detected,
        [Logged::DefectDetected {
            defect: id,
            stage: Stage::Tip
        }]
    );

    // The run files its own regression ticket for `gamma-1`; its landing fixes the defect.
    let repair = TicketId(40);
    state.regressions.push(OpenRegression {
        check: "gamma-1".to_owned(),
        ticket: repair,
        culprit: Some(CommitId(0)),
        filed: t1,
        deferred: false,
    });
    step(&mut defects, t1, &mut state);
    state.staging.push(land(1, repair, t2));
    let logged = step(&mut defects, t2, &mut state);
    assert!(logged.contains(&Logged::DefectFixed { defect: id }));
    // The landing closes the regression, so a later failure of the check files again.
    assert!(state.regressions.is_empty());
    assert!(defects.present(Subject::Commit(CommitId(0))).contains(&id));
    assert!(!defects.present(Subject::Commit(CommitId(1))).contains(&id));
}

#[test]
fn a_revert_fixes_only_its_culprits_defects_and_outside_defects_appear_at_the_tip() {
    let b = history();
    let (before, after) = (
        SimTime::from_timestamp(b.at(4.0)),
        SimTime::from_timestamp(b.at(5.0)),
    );
    let mut defects = Defects::new(&b.build(), &Scenario::default(), 0);
    let mut state = State::new(Scenario::default());
    state.staging.push(land(0, T1, before));
    step(&mut defects, before, &mut state);
    let outside = defects
        .all()
        .iter()
        .find(|d| d.origin == Origin::Outside)
        .unwrap()
        .id;
    assert_eq!(defects.get(outside).commit, None);
    let logged = step(&mut defects, after, &mut state);
    assert_eq!(
        logged,
        [Logged::DefectIntroduced {
            defect: outside,
            commit: CommitId(0)
        }]
    );
    state.staging.push(commit(
        1,
        Landing::Revert {
            culprit: CommitId(0),
        },
        after,
    ));
    let logged = step(&mut defects, after, &mut state);
    // T1's gate defect and the outside defect both sit on the reverted commit, but only T1's
    // landing brought one: the outside defect outlives the revert.
    assert_eq!(logged.len(), 1);
    assert_eq!(defects.present(Subject::Commit(CommitId(1))), vec![outside]);
}

#[test]
fn deleting_the_only_detector_makes_a_defect_undetectable_and_it_escapes_to_master() {
    for delete in ["alpha-2", "alp*"] {
        let mut b = FixtureBuilder::new()
            .ticket("T1", true, &["core"])
            .check("alpha-2", "alpha", 1.0)
            .command("m", "T1", "s1", "land", "land", None, 1.0, (60.0, 60.0))
            .command("m", "T1", "s1", "land", "land", None, 2.0, (60.0, 60.0))
            .defect(1, "alpha-2", false, None);
        let at = SimTime::from_timestamp(b.at(3.0));
        let snapshot: Snapshot = b.snapshot_mut().clone();
        for (scenario, detectable) in [
            (Scenario::default(), true),
            (
                Scenario::parse(&format!("[checks]\ndelete = [\"{delete}\"]")).unwrap(),
                false,
            ),
        ] {
            let mut defects = Defects::new(&snapshot, &scenario, 0);
            let mut state = State::new(scenario);
            state.staging.push(land(0, T1, at));
            step(&mut defects, at, &mut state);
            let mut fx = Effects::default();
            let subject = Subject::Commit(CommitId(0));
            assert_eq!(
                defects.run(at, Stage::Tip, subject, "alpha-2", &state, &mut fx),
                detectable
            );
            assert_eq!(defects.get(DefectId(0)).detected.is_some(), detectable);
            state.master = Some(CommitId(0));
            step(&mut defects, at, &mut state);
            assert_eq!(
                defects.escaped().map(|d| d.id).collect::<Vec<_>>(),
                [DefectId(0)]
            );
        }
    }
}

#[test]
fn a_switched_off_check_or_stage_detects_nothing() {
    let snapshot = history().build();
    let defects = Defects::new(&snapshot, &Scenario::default(), 0);
    let off_stage = State::new(Scenario::parse("[stage]\nalpha = \"off\"").unwrap());
    assert!(!defects.detects(&off_stage, DefectId(0), "alpha-1"));
    let mut off_record = State::new(Scenario::default());
    off_record.checks.insert(
        "alpha-1".to_owned(),
        ignite_sim::state::CheckRecord {
            family: "alpha".to_owned(),
            cost: ignite_core::score::Cost::Billions(1.0),
            areas: std::collections::BTreeMap::default(),
            on: false,
            protected: false,
        },
    );
    assert!(!defects.detects(&off_record, DefectId(0), "alpha-1"));
    assert!(defects.detects(&off_record, DefectId(0), "alpha-2"));
}

#[test]
fn a_replacement_that_detects_half_keeps_about_half_the_detectors_with_one_draw_per_seed() {
    let snapshot = history().build();
    let scenario = Scenario::parse("[checks.replace.alpha]\ndetect = 0.5").unwrap();
    let state = State::new(scenario.clone());
    let kept = |seed: u64| -> Vec<bool> {
        let defects = Defects::new(&snapshot, &scenario, seed);
        ["alpha-1", "alpha-2"]
            .iter()
            .map(|c| defects.detects(&state, DefectId(0), c))
            .collect()
    };
    let mut total = 0;
    for seed in 0..1000 {
        let draw = kept(seed);
        assert_eq!(draw, kept(seed));
        total += draw.iter().filter(|k| **k).count();
    }
    // 2000 draws at 0.5: the standard deviation is about 22.
    assert!((900..=1100).contains(&total), "{total}");
    // A family with no replacement keeps every detector.
    let other = Defects::new(&snapshot, &scenario, 0);
    let tip = other
        .all()
        .iter()
        .find(|d| d.origin == Origin::Tip)
        .unwrap()
        .id;
    assert!(other.detects(&state, tip, "beta-1"));
}

#[test]
fn flakes_reproduce_the_recorded_rate_and_reruns_follow_the_verdict_rules() {
    let mut b = FixtureBuilder::new().check("alpha-1", "alpha", 1.0);
    let at = b.at(1.0);
    let s = b.snapshot_mut();
    for day in ["2026-12-01", "2026-12-02"] {
        s.check_days.push(CheckDay {
            day: day.to_owned(),
            check_name: "alpha-1".to_owned(),
            stage: "gate".to_owned(),
            runs: 100,
            failures: 5,
            cpu_s: 10.0,
        });
    }
    for _ in 0..10 {
        s.flakes.push(Flake {
            check_name: "alpha-1".to_owned(),
            commit_sha: "c".to_owned(),
            machine: "m".to_owned(),
            at,
        });
    }
    let defects = Defects::new(&b.build(), &Scenario::default(), 0);
    assert!((defects.flake_rate("alpha-1") - 0.05).abs() < 1e-12);
    let mut rng = Rng::stream(3, "test");
    let n = 100_000;
    let flaked = (0..n)
        .filter(|_| defects.flake("alpha-1", &mut rng))
        .count();
    let rate = flaked as f64 / f64::from(n);
    assert!((rate - 0.05).abs() < 0.003, "{rate}");
    assert!(!defects.flake("never-flaked", &mut rng));

    assert_eq!(defects.verdict("alpha-1", true, &mut rng), Outcome::Fail);
    let verdicts: Vec<Outcome> = (0..n)
        .map(|_| defects.verdict("alpha-1", false, &mut rng))
        .collect();
    let flaky = verdicts.iter().filter(|v| **v == Outcome::Flaky).count();
    let failed = verdicts.iter().filter(|v| **v == Outcome::Fail).count();
    // Flaky when the first run flakes and the rerun passes; failed when both flake.
    assert!(
        (flaky as f64 / f64::from(n) - 0.0475).abs() < 0.003,
        "{flaky}"
    );
    assert!(
        (failed as f64 / f64::from(n) - 0.0025).abs() < 0.001,
        "{failed}"
    );
}

#[test]
fn a_synthetic_ticket_carries_copies_of_its_originals_defects() {
    let b = history();
    let at = SimTime::from_timestamp(b.at(3.0));
    let mut defects = Defects::new(&b.build(), &Scenario::default(), 0);
    let built = defects.all().len() as u32;
    let copy = TicketId(70);
    let ids = defects.copy_for(T1, copy);
    assert_eq!(ids, [DefectId(built)]);
    let d = defects.get(ids[0]);
    assert_eq!(
        (d.origin, d.landing, d.copy_of),
        (Origin::Copy, Some(copy), Some(DefectId(0)))
    );
    assert_eq!(detectors(&defects, built), names(&["alpha-1", "alpha-2"]));
    let mut state = State::new(Scenario::default());
    let tree = Subject::Tree {
        base: None,
        ticket: copy,
    };
    assert_eq!(defects.present(tree), ids);
    state.staging.push(land(0, copy, at));
    let logged = step(&mut defects, at, &mut state);
    assert_eq!(
        logged,
        [Logged::DefectIntroduced {
            defect: ids[0],
            commit: CommitId(0)
        }]
    );
    // The original is still waiting for T1's landing.
    assert_eq!(defects.get(DefectId(0)).commit, None);
}

#[test]
fn explain_prints_the_counts_the_fixture_implies() {
    let expected = "defects from the snapshot: 4\n  \
                    by origin: gate 2, outside 1, tip 1\n  \
                    by kind: none 1, product 2, test-only 1\n  \
                    by family: alpha 2, beta 1, gamma 1\n";
    let path = common::temp_path("defects-explain.db");
    let snapshot = history().write(&path).unwrap();
    assert_eq!(
        Defects::new(&snapshot, &Scenario::default(), 0).explain(),
        expected
    );
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ignite-sim"))
        .arg("run")
        .arg(common::baseline())
        .arg("--snapshot")
        .arg(&path)
        .args(["--seed", "0", "--explain", "defects"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains(&format!("seed 0:\n{expected}")), "{stdout}");
}

/// A product defect with `check` as its only detector, brought by `landing` (`None` for an
/// outside defect) and fixed by `fixed_by`'s landing.
fn product_defect(
    id: u32,
    origin: Origin,
    landing: Option<TicketId>,
    fixed_by: Option<TicketId>,
    check: &str,
) -> Defect {
    Defect {
        id: DefectId(id),
        origin,
        landing,
        kind: Kind::Product,
        family: "alpha".to_owned(),
        detectors: [(check.to_owned(), 0.0)].into(),
        appears: None,
        fixed_by,
        copy_of: None,
        introduced: None,
        commit: None,
        detected: None,
        fixed: None,
        fixed_at: None,
        escaped: None,
    }
}

fn hand_written(list: Vec<Defect>) -> Defects {
    Defects::from_defects(
        list,
        BTreeMap::default(),
        BTreeMap::default(),
        Rng::stream(0, "test"),
    )
}

#[test]
fn an_outside_defect_that_appears_while_master_is_the_tip_escapes_at_once() {
    let b = FixtureBuilder::new();
    let (t0, t1, t2) = (
        SimTime::from_timestamp(b.at(1.0)),
        SimTime::from_timestamp(b.at(2.0)),
        SimTime::from_timestamp(b.at(3.0)),
    );
    let mut outside = product_defect(0, Origin::Outside, None, Some(R1), "alpha-1");
    outside.appears = Some(t1);
    let mut defects = hand_written(vec![outside]);
    let mut state = State::new(Scenario::default());
    state.staging.push(land(0, T1, t0));
    state.master = Some(CommitId(0));
    step(&mut defects, t0, &mut state);
    assert_eq!(defects.get(DefectId(0)).escaped, None);
    // It appears at the tip, which is `master`: nothing moves `master`, yet it has escaped.
    let logged = step(&mut defects, t1, &mut state);
    assert_eq!(
        logged,
        [Logged::DefectIntroduced {
            defect: DefectId(0),
            commit: CommitId(0)
        }]
    );
    assert_eq!(defects.get(DefectId(0)).escaped, Some(t1));
    // Its fix becoming `master` next leaves it escaped.
    state.staging.push(land(1, R1, t2));
    state.master = Some(CommitId(1));
    step(&mut defects, t2, &mut state);
    assert_eq!(defects.get(DefectId(0)).fixed, Some(t2));
    assert_eq!(defects.get(DefectId(0)).escaped, Some(t1));
}

#[test]
fn a_repair_that_lands_before_its_culprit_fixes_the_defect_when_the_culprit_lands() {
    let b = FixtureBuilder::new();
    let (t0, t1) = (
        SimTime::from_timestamp(b.at(1.0)),
        SimTime::from_timestamp(b.at(2.0)),
    );
    let mut defects = hand_written(vec![product_defect(
        0,
        Origin::Tip,
        Some(T2),
        Some(R1),
        "beta-1",
    )]);
    let mut state = State::new(Scenario::default());
    state.staging.push(land(0, R1, t0));
    assert!(step(&mut defects, t0, &mut state).is_empty());
    state.staging.push(land(1, T2, t1));
    let logged = step(&mut defects, t1, &mut state);
    assert_eq!(
        logged,
        [
            Logged::DefectIntroduced {
                defect: DefectId(0),
                commit: CommitId(1)
            },
            Logged::DefectFixed {
                defect: DefectId(0)
            }
        ]
    );
    // No commit holds it, so no check fails on it and `master` reaching it lets nothing escape.
    assert!(defects.present(Subject::Commit(CommitId(1))).is_empty());
    state.master = Some(CommitId(1));
    step(&mut defects, t1, &mut state);
    assert_eq!(defects.escaped().count(), 0);
}
