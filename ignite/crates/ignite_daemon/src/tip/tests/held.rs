//! While `master` is held back a failed round runs every family and the checks past the budget,
//! a failed round carries what it selected and did not run to the next round, and the round's
//! record says how many of its selected checks ran.
//!
//! On 2026-12-09 `master` waited on four rounds in a row, and each found failures the round
//! before had not reached: one family's failure stopped the others, and a check past the budget
//! whose inputs had not changed was selected only on a later round.

use std::collections::BTreeMap;

use ignite_core::budget::DEFAULT_TIP_RATE;
use ignite_core::gate::{GateCheck, History};
use ignite_core::protocol::hub::OpenRegression;
use ignite_core::score::{AreaRecord, Cost};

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

/// `<family>:<text>`, reading `src/<text>`, with an input hash of `hash` repeated.
fn in_family(family: &str, text: &str, hash: char) -> TipCheck {
    let mut check = check(text, hash);
    check.family = family.to_owned();
    check.check = name(&format!("{family}:{text}"));
    check.key.check.clone_from(&check.check);
    check
}

/// The three breakages of one night, at tip `bbbb000`: `first:a` and `second:b` are within a
/// budget of two checks, and `third:c` is past it with `third:d`. All but `third:d` fail.
fn three_breakages(world: &World) -> (Context, Commit) {
    let mut ctx = world.ctx("m-1");
    ctx.config.tip.seconds = 250.0 / DEFAULT_TIP_RATE;
    let tip = commit("bbbb000");
    world.work.add_landing("tk.30", &["bbbb000"], &["src/a"]);
    *world.work.scoring.lock().unwrap() = Some(Scoring {
        areas: vec!["src".to_owned()],
        checks: vec![
            scored("first:a", 9),
            scored("second:b", 6),
            scored("third:c", 1),
            scored("third:d", 0),
        ],
    });
    world.land(&tip);
    world.work.set_checks(
        &tip,
        vec![
            in_family("first", "a", 'a'),
            in_family("second", "b", 'b'),
            in_family("third", "c", 'c'),
            in_family("third", "d", 'd'),
        ],
    );
    for failing in ["first:a", "second:b", "third:c"] {
        world.work.set_outcome(&tip, &name(failing), Outcome::Fail);
    }
    (ctx, tip)
}

fn reported(world: &World) -> Vec<String> {
    let mut checks: Vec<String> = world
        .hub
        .regressions()
        .iter()
        .map(|report| report.check.to_string())
        .collect();
    checks.sort();
    checks.dedup();
    checks
}

/// Once `master` has been held back for `[tip] held_minutes`, one round reports all three
/// breakages: the failure in `first` stops neither `second` nor the checks past the budget.
#[test]
fn a_round_while_master_is_held_reports_every_failure_at_once() {
    let world = World::new();
    let (ctx, tip) = three_breakages(&world);
    world
        .clock
        .advance(ctx.config.tip.held_minutes * 60.0 + 60.0);

    let outcome = world.verifier().verify(&ctx, &tip).unwrap();

    assert_eq!(
        outcome,
        TipOutcome::Failed {
            checks: vec![name("first:a"), name("second:b")],
            promoted: None,
        }
    );
    assert_eq!(reported(&world), ["first:a", "second:b", "third:c"]);
    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert!(budget.master_held, "{budget:?}");
    assert_eq!((budget.selected_ran, budget.stopped), (2, 0), "{budget:?}");
    assert_eq!(budget.swept, 2, "{budget:?}");
}

/// Before `master` counts as held, the failure in `first` stops `second`. The round's record
/// says one selected check was stopped, and the next round runs it before `master` moves
/// although a newly scored check now fills the budget.
#[test]
fn a_failed_round_carries_its_unrun_checks_to_the_next_round() {
    let world = World::new();
    let (ctx, tip) = three_breakages(&world);
    let mut verifier = world.verifier();

    let outcome = verifier.verify(&ctx, &tip).unwrap();

    assert_eq!(
        outcome,
        TipOutcome::Failed {
            checks: vec![name("first:a")],
            promoted: None,
        }
    );
    assert_eq!(reported(&world), ["first:a"]);
    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert!(!budget.master_held);
    assert_eq!((budget.selected_ran, budget.stopped), (1, 1), "{budget:?}");
    assert!(budget.summary().contains("1 stopped by a failure"));

    // The report opens a regression ticket, so the next round runs its selection past the
    // cached failure of `first:a`. The next landing adds `fourth:e`, scored above everything,
    // which with that cached failure fills the budget, and which fails as well. `second:b`
    // still runs before `master` moves, and its family before `fourth`, which a failure there
    // would otherwise stop again.
    world.hub.set_open_regressions(vec![OpenRegression {
        check: name("first:a"),
        ticket: ticket("tk.open"),
        off: false,
    }]);
    let next = commit("cccc000");
    world.work.add_landing("tk.31", &["cccc000"], &["src/e"]);
    let mut scoring = world.work.scoring.lock().unwrap().clone().unwrap();
    scoring.checks.push(scored("fourth:e", 19));
    *world.work.scoring.lock().unwrap() = Some(scoring);
    world.land(&next);
    let mut checks = world.work.listed(&tip);
    checks.push(in_family("fourth", "e", 'e'));
    world.work.set_checks(&next, checks);
    for failing in ["first:a", "second:b", "third:c", "fourth:e"] {
        world.work.set_outcome(&next, &name(failing), Outcome::Fail);
    }

    let outcome = verifier.verify(&ctx, &next).unwrap();

    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert_eq!(budget.carried, 1, "{budget:?}");
    assert_eq!(
        outcome,
        TipOutcome::Failed {
            checks: vec![name("first:a"), name("second:b")],
            promoted: None,
        }
    );
    assert!(reported(&world).contains(&"second:b".to_owned()));
}

/// A round that could not score its checks has no budget, so every check it listed was required
/// only for want of a selection. When it fails it carries none of them: the next round makes its
/// own selection. Before, such a round carried every check it had not run, and later rounds had
/// to run them all before `master` could move.
#[test]
fn a_failed_round_without_a_budget_carries_nothing() {
    let world = World::new();
    let (ctx, tip) = three_breakages(&world);
    let scoring = world.work.scoring.lock().unwrap().take();
    let mut verifier = world.verifier();

    let outcome = verifier.verify(&ctx, &tip).unwrap();

    assert!(
        matches!(&outcome, TipOutcome::Failed { checks, .. } if checks.contains(&name("first:a"))),
        "{outcome:?}"
    );
    assert!(world.hub.tip_rounds().pop().unwrap().budget.is_none());

    world.hub.set_open_regressions(vec![OpenRegression {
        check: name("first:a"),
        ticket: ticket("tk.open"),
        off: false,
    }]);
    let next = commit("cccc000");
    world.work.add_landing("tk.31", &["cccc000"], &["src/e"]);
    *world.work.scoring.lock().unwrap() = scoring;
    world.land(&next);
    let checks = world.work.listed(&tip);
    world.work.set_checks(&next, checks);
    for failing in ["first:a", "second:b", "third:c"] {
        world.work.set_outcome(&next, &name(failing), Outcome::Fail);
    }

    verifier.verify(&ctx, &next).unwrap();

    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert_eq!(budget.carried, 0, "{budget:?}");
}

/// While `master` is held back, the failure in `first` is filed as soon as that family
/// finishes, while the round still runs `second` and waits on a Windows check that only
/// another machine can run. The hub then has a ticket for it before the round's verdict, and
/// the round's own culprit search does not file it a second time.
#[test]
fn a_held_round_files_a_failure_before_it_finishes() {
    let world = World::new();
    let (ctx, tip) = three_breakages(&world);
    let mut windows = in_family("other", "w", 'e');
    windows.key.platform = Some(ignite_core::config::Os::Windows);
    windows.runnable = false;
    let mut checks = world.work.listed(&tip);
    checks.push(windows);
    world.work.set_checks(&tip, checks);
    world
        .clock
        .advance(ctx.config.tip.held_minutes * 60.0 + 60.0);
    let seen = Arc::new(std::sync::Mutex::new(None));
    let hub = world.hub.clone();
    let record = seen.clone();
    world.work.on_family_run.lock().unwrap().insert(
        (tip.clone(), "second".to_owned()),
        Arc::new(move || {
            let filed: Vec<String> = hub
                .regressions()
                .iter()
                .map(|report| report.check.to_string())
                .collect();
            *record.lock().unwrap() = Some(filed);
        }),
    );

    let outcome = world.verifier().verify(&ctx, &tip).unwrap();

    assert_eq!(
        seen.lock().unwrap().clone(),
        Some(vec!["first:a".to_owned()]),
        "first:a was not filed while second ran"
    );
    assert!(
        matches!(&outcome, TipOutcome::Failed { checks, .. } if checks.contains(&name("first:a"))),
        "{outcome:?}"
    );
    let first: Vec<_> = world
        .hub
        .regressions()
        .into_iter()
        .filter(|report| report.check == name("first:a"))
        .collect();
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(
        first[0].search,
        Some(ignite_core::tipround::CulpritSearch::NotRun {
            why: super::super::held_filing::WHY.to_owned(),
        })
    );
}
