//! A failed round runs the checks past the tip budget that its culprit may have broken, and
//! reports their failures in the same round.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use ignite_core::budget::DEFAULT_TIP_RATE;
use ignite_core::gate::{GateCheck, History};
use ignite_core::protocol::hub::OpenRegression;
use ignite_core::score::{AreaRecord, Cost};
use ignite_core::tipround::{TipCandidate, TipCandidateUpdate};

use super::*;
use crate::checks::Scoring;

/// A record of `failures` in 20 runs after changes to `src`, at 100 billion a run.
fn scored(text: &str, failures: u32) -> GateCheck {
    GateCheck {
        last_result: None,
        family_startup: Cost::Billions(0.0),
        check: name(text),
        always: false,
        edited: false,
        inputs_changed: false,
        digest_changed: false,
        cached: false,
        history: Some(History {
            areas: BTreeMap::from([("src".to_owned(), AreaRecord { runs: 20, failures })]),
            median_cost: Cost::Billions(100.0),
        }),
        family_rate: 0.01,
        family_median_cost: Cost::Billions(100.0),
        needs: Vec::new(),
        group: None,
        regression: None,
        held: false,
    }
}

/// A world whose tip `tip` lists `unit:a` to `unit:d` with a budget that fits only `unit:a`,
/// which fails there, as `failing` do. Returns the context to verify with.
fn budgeted(world: &World, tip: &Commit, failing: &[&str]) -> Context {
    let mut ctx = world.ctx("m-1");
    ctx.config.tip.seconds = 150.0 / DEFAULT_TIP_RATE;
    *world.work.scoring.lock().unwrap() = Some(Scoring {
        areas: vec!["src".to_owned()],
        checks: vec![
            scored("unit:a", 9),
            scored("unit:b", 1),
            scored("unit:c", 1),
            scored("unit:d", 0),
        ],
    });
    world.land(tip);
    world.work.set_checks(
        tip,
        vec![
            check("a", 'a'),
            check("b", 'b'),
            check("c", 'c'),
            check("d", 'd'),
        ],
    );
    for text in failing {
        world.work.set_outcome(tip, &name(text), Outcome::Fail);
    }
    ctx
}

/// The checks run at `at`, in order.
fn ran_at(world: &World, at: &Commit) -> Vec<String> {
    world
        .work
        .runs()
        .into_iter()
        .filter(|(_, commit, _, _)| commit == at)
        .flat_map(|(_, _, checks, _)| checks)
        .map(|check| check.to_string())
        .collect()
}

#[test]
fn a_culprit_that_breaks_checks_past_the_budget_has_them_all_reported_in_one_round() {
    let world = World::new();
    let tip = commit("bbbb000");
    world
        .work
        .add_landing("tk.30", &["bbbb000"], &["src/a", "src/b", "src/c"]);
    let ctx = budgeted(&world, &tip, &["unit:a", "unit:b", "unit:c"]);

    let outcome = world.verifier().verify(&ctx, &tip).unwrap();

    assert_eq!(
        outcome,
        TipOutcome::Failed {
            checks: vec![name("unit:a")],
            promoted: None,
        }
    );
    // `unit:d` reads nothing the culprit changed.
    assert_eq!(ran_at(&world, &tip), ["unit:a", "unit:b", "unit:c"]);
    let mut reported: Vec<(String, Option<TicketId>)> = world
        .hub
        .regressions()
        .into_iter()
        .map(|report| (report.check.to_string(), report.caused_by))
        .collect();
    reported.sort();
    let culprit = Some(ticket("tk.30"));
    assert_eq!(
        reported,
        [
            ("unit:a".to_owned(), culprit.clone()),
            ("unit:b".to_owned(), culprit.clone()),
            ("unit:c".to_owned(), culprit),
        ]
    );
    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert_eq!(budget.swept, 2);
    assert_eq!(budget.unrun, BTreeMap::from([("unit".to_owned(), 1)]));
}

#[test]
fn a_check_past_the_budget_whose_inputs_the_culprit_left_alone_waits() {
    let world = World::new();
    let tip = commit("bbbb000");
    world.work.add_landing("tk.30", &["bbbb000"], &["src/a"]);
    // `unit:d` would fail too, but its inputs are not the culprit's.
    let ctx = budgeted(&world, &tip, &["unit:a", "unit:d"]);

    world.verifier().verify(&ctx, &tip).unwrap();

    assert_eq!(ran_at(&world, &tip), ["unit:a"]);
    let reports = world.hub.regressions();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].caused_by, Some(ticket("tk.30")));
    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert_eq!(budget.swept, 0);
}

#[test]
fn a_failure_with_no_single_culprit_runs_no_sweep() {
    let world = World::new();
    let tip = commit("dddd000");
    for (ticket_id, at) in [
        ("tk.1", "bbbb000"),
        ("tk.2", "cccc000"),
        ("tk.3", "dddd000"),
    ] {
        world
            .work
            .add_landing(ticket_id, &[at], &["src/a", "src/b", "src/c"]);
    }
    // The search cannot narrow the three candidates, so it ends with a range.
    world
        .work
        .set_outcome(&commit("bbbb000"), &name("unit:a"), Outcome::Incomplete);
    let ctx = budgeted(&world, &tip, &["unit:a", "unit:b", "unit:c"]);

    world.verifier().verify(&ctx, &tip).unwrap();

    assert_eq!(ran_at(&world, &tip), ["unit:a"]);
    let reports = world.hub.regressions();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].caused_by, None);
    assert_eq!(reports[0].suspects.len(), 3);
}

#[test]
fn the_sweep_yields_to_a_replacement_after_reporting_the_required_failure() {
    let world = World::new();
    let tip = commit("bbbb000");
    let replacement = commit("cccc000");
    world
        .work
        .add_landing("tk.30", &["bbbb000"], &["src/a", "src/b", "src/c"]);
    let ctx = budgeted(&world, &tip, &["unit:a", "unit:b", "unit:c"]);
    let family_runs = AtomicUsize::new(0);
    world.work.before_batches.lock().unwrap().insert(
        "unit".to_owned(),
        Arc::new({
            let hub = world.hub.clone();
            let git = world.git.clone();
            let replacement = replacement.clone();
            move || {
                if family_runs.fetch_add(1, Ordering::Relaxed) == 1 {
                    git.set_tip("staging", replacement.clone());
                    let expected = hub.tip_candidate().unwrap();
                    assert!(
                        hub.update_tip_candidate(&TipCandidateUpdate {
                            superseding: false,
                            expected,
                            replacement: TipCandidate::staging(replacement.clone()),
                        })
                        .unwrap()
                    );
                }
            }
        }),
    );

    let outcome = world.verifier().verify(&ctx, &tip).unwrap();

    assert_eq!(
        outcome,
        TipOutcome::Failed {
            checks: vec![name("unit:a")],
            promoted: None
        }
    );
    assert_eq!(ran_at(&world, &tip), ["unit:a"]);
    let reports = world.hub.regressions();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].caused_by, Some(ticket("tk.30")));
    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert_eq!(budget.swept, 0);
    assert_eq!(budget.ended_by, Some(replacement));
    assert_eq!(budget.unrun, BTreeMap::from([("unit".to_owned(), 3)]));
}

/// A failure that already has a regression ticket holds `master` until its fix lands, so the
/// round runs every check past the budget, whatever its inputs, and reports the new breakage
/// at once. It hands the candidate to newer `staging` only after that.
#[test]
fn a_round_held_only_by_ticketed_failures_sweeps_every_check_past_the_budget() {
    let world = World::new();
    let tip = commit("bbbb000");
    world.work.add_landing("tk.30", &["bbbb000"], &["src/a"]);
    let ctx = budgeted(&world, &tip, &["unit:a", "unit:d"]);
    world.hub.set_open_regressions(vec![OpenRegression {
        check: name("unit:a"),
        ticket: ticket("tk.open"),
        off: false,
    }]);
    assert!(
        world
            .hub
            .update_tip_candidate(&TipCandidateUpdate {
                superseding: false,
                expected: None,
                replacement: TipCandidate::staging(tip.clone()),
            })
            .unwrap()
    );
    let handed_on_while_sweeping = Arc::new(AtomicUsize::new(0));
    world.work.before_batches.lock().unwrap().insert(
        "unit".to_owned(),
        Arc::new({
            let hub = world.hub.clone();
            let handed_on = handed_on_while_sweeping.clone();
            move || {
                if hub.tip_candidate().unwrap().unwrap().retry_on_new_tip {
                    handed_on.fetch_add(1, Ordering::Relaxed);
                }
            }
        }),
    );

    let outcome = world.verifier().verify(&ctx, &tip).unwrap();

    assert_eq!(
        outcome,
        TipOutcome::Failed {
            checks: vec![name("unit:a")],
            promoted: None,
        }
    );
    let mut ran = ran_at(&world, &tip);
    ran.sort();
    assert_eq!(ran, ["unit:a", "unit:b", "unit:c", "unit:d"]);
    assert!(
        world
            .hub
            .regressions()
            .iter()
            .any(|report| report.check == name("unit:d"))
    );
    assert_eq!(handed_on_while_sweeping.load(Ordering::Relaxed), 0);
    assert!(world.hub.tip_candidate().unwrap().unwrap().retry_on_new_tip);
}
