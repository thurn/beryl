//! The selected checks on verdict replays that combine edits to the same path.

use ignite_core::protocol::hub::RunStage;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use ignite_core::protocol::client::Exit;
use ignite_core::protocol::{Class, Outcome};
use ignite_core::traits::{Clock, Hub};

use super::super::fakes::edits;
use super::{World, base_of, checked_out, in_verdict_mode, store_verdict, world};
use crate::checks::{BatchCallbacks, RunOptions, tip_test_runner};
use crate::land::attribution;
use crate::land::env::{GateTree, LandGate, LandTrees};
use crate::tip::{CheckTipWork, TipWork};

const OTHER_EDIT: &str = "top\nseparator\nextra bottom\nbottom\n";
const BOTH_EDITS: &str = "top\nextra top\nseparator\nextra bottom\nbottom\n";

fn recheck_world(check: &str) -> World {
    let mut world = in_verdict_mode(world());
    world.ctx.config.land.recheck_on_overlap = vec![check.parse().unwrap()];
    world
}

fn hold_one_edit(world: &World) {
    world.hold(
        "tree-01",
        "t.1",
        "local_a",
        &[("a.txt", "top\nextra top\nseparator\nbottom\n")],
    );
}

fn overlapping_replay(check: &str) -> World {
    let world = recheck_world(check);
    world
        .git
        .land_other(&[("a.txt", "top\nseparator\nbottom\n")]);
    hold_one_edit(&world);
    world.git.land_other(&[("a.txt", OTHER_EDIT)]);
    queue_merged_file(&world);
    world
}

fn queue_merged_file(world: &World) {
    world
        .git
        .repo
        .lock()
        .unwrap()
        .replay_merges
        .push_back(edits(&[("a.txt", BOTH_EDITS)]));
}

#[test]
fn separately_passing_edits_that_fail_after_replay_leave_staging_alone() {
    let world = overlapping_replay("unit:a");
    world
        .gate
        .broken_by
        .lock()
        .unwrap()
        .push(("unit:a", "a.txt", BOTH_EDITS));
    let tip = world.git.tip_now();
    let head = checked_out(&world);
    let tree = GateTree {
        tree: "probe".parse().unwrap(),
        path: PathBuf::from("/ignite-test-trees/probe"),
    };
    let options = RunOptions {
        verb: "test".to_owned(),
        class: Class::Land,
        stage: RunStage::Gate,
        rerun: false,
        ticket: None,
        session: None,
        reserve: None,
    };
    for commit in [&head, &tip] {
        world.git.check_out(&tree.path, commit);
        let checked = world.gate.run_checks(
            &world.ctx,
            &tree,
            &world.ctx.config.land.recheck_on_overlap,
            &options,
        );
        assert_eq!(checked[0].outcome, Outcome::Pass);
    }

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert_eq!(world.gate.judged.lock().unwrap().len(), 1);
    assert_eq!(reply.json.unwrap()["failures"][0]["check"], "unit:a");
    assert!(reply.text.contains("passes on staging"), "{}", reply.text);
    assert_eq!(world.git.tip_now(), tip);
    assert_eq!(checked_out(&world), head);
    assert!(world.git.pushes().is_empty());
    assert!(world.landings().is_empty());
    assert!(world.landing.records.all().unwrap().is_empty());
    assert!(world.hub.hub.regressions().is_empty());
}

#[test]
fn attribution_and_tip_checks_leave_a_tree_for_the_exact_replay_recheck() {
    let world = overlapping_replay("unit:a");
    world.add_landing_tree("landing-2");
    world.add_landing_tree("landing-3");
    let head = checked_out(&world);
    let tip = world.git.tip_now();
    let attribution = world
        .trees
        .lease_landing_keeping(attribution::NAME, &tip, 1)
        .unwrap()
        .unwrap();
    let (ctx, checks) = tip_test_runner();
    let work = CheckTipWork {
        checks,
        trees: world.trees.clone(),
        landing_trees: 3,
        tree_wait: crate::tip::TreeWait::default(),
        round_tree: crate::tip::RoundTree::default(),
    };
    let callbacks = BatchCallbacks {
        claim: &|_| {
            assert_eq!(world.trees.held.lock().unwrap().len(), 2);
            assert!(work.cached_checks(&ctx, &tip).unwrap().is_none());

            let reply = world.land_as("tree-01", "local_a");

            assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
            assert!(reply.text.contains("unit:a passed"), "{}", reply.text);
            let runs = world.gate.checks_runs.lock().unwrap();
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].0, PathBuf::from("/ignite-test-trees/landing-1"));
            assert_eq!(runs[0].1, ["unit:a"]);
            let pushes = world.git.pushes();
            assert_eq!(pushes.len(), 1);
            assert_eq!(
                world.git.repo.lock().unwrap().checked_out[&runs[0].0],
                pushes[0].1
            );
            assert_eq!(checked_out(&world), head);
            true
        },
        failed: &|_| {},
        stop: None,
    };
    let batch_tree = work
        .lease_batch_tree(&ctx, &tip, &["unit".to_owned()])
        .unwrap()
        .unwrap();
    let (runs, ran) = work.run_batches(
        &ctx,
        crate::tip::BatchTarget {
            commit: &tip,
            tree: Some(batch_tree.id()),
        },
        "unit",
        &[(0, vec!["unit:a".parse().unwrap()])],
        &callbacks,
        true,
    );

    assert_eq!(ran, 1);
    assert_eq!(runs[0].outcome, Outcome::Pass);
    drop(batch_tree);
    world
        .trees
        .release_landing(&attribution.tree, Some(&tip))
        .unwrap();
}

#[test]
fn a_configured_check_is_skipped_on_the_gated_base_and_on_disjoint_replays() {
    for disjoint in [false, true] {
        let world = recheck_world("unit:a");
        hold_one_edit(&world);
        store_verdict(&world, &world.git.tip_now());
        if disjoint {
            world.git.land_other(&[("c.txt", "other")]);
        }

        let reply = world.land_as("tree-01", "local_a");

        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
        assert!(world.gate.checks_runs.lock().unwrap().is_empty());
        assert!(world.trees.leased.lock().unwrap().is_empty());
        assert_eq!(world.git.pushes().len(), 1);
    }
}

#[test]
fn a_rejected_push_checks_the_replacement_overlapping_replay() {
    let world = overlapping_replay("unit:both");
    store_verdict(&world, &base_of(&world));
    queue_merged_file(&world);
    world
        .git
        .landed_before_push
        .lock()
        .unwrap()
        .push_back(vec![("b.txt", "new input")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(reply.json.unwrap()["passes"], 2);
    let runs = world.gate.checks_runs.lock().unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|(_, checks)| checks == &["unit:both"]));
    let pushes = world.git.pushes();
    assert_eq!(pushes.len(), 1);
    assert_eq!(
        world.git.repo.lock().unwrap().checked_out[&runs[1].0],
        pushes[0].1
    );
}

#[test]
fn a_missing_replay_result_refuses_the_push_and_names_the_check() {
    let world = overlapping_replay("unit:missing");
    let tip = world.git.tip_now();

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    let failures = &reply.json.as_ref().unwrap()["failures"];
    assert_eq!(failures[0]["check"], "unit:missing");
    assert_eq!(failures[0]["outcome"], "incomplete");
    assert_eq!(world.git.tip_now(), tip);
    assert!(world.git.pushes().is_empty());
}

#[test]
fn a_replay_check_that_already_fails_on_staging_is_filed_against_its_parent() {
    let world = overlapping_replay("unit:a");
    world.gate.broken_by.lock().unwrap().extend([
        ("unit:a", "a.txt", BOTH_EDITS),
        ("unit:a", "a.txt", OTHER_EDIT),
    ]);
    let tip = world.git.tip_now();

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(
        reply.text.contains("unit:a already fails on staging"),
        "{}",
        reply.text
    );
    let reports = world.hub.hub.regressions();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].first_bad, tip);
    assert_eq!(world.git.pushes().len(), 1);
}

#[test]
fn a_failed_regression_filing_on_replay_reports_the_hub_error_and_can_be_retried() {
    let world = overlapping_replay("unit:a");
    world.enable_regression_routes();
    let verified = base_of(&world);
    world
        .git
        .repo
        .lock()
        .unwrap()
        .other_tips
        .insert("master".to_owned(), verified);
    world.gate.broken_by.lock().unwrap().extend([
        ("unit:a", "a.txt", BOTH_EDITS),
        ("unit:a", "a.txt", OTHER_EDIT),
    ]);
    let tip = world.git.tip_now();
    world
        .hub
        .landing_regression_down
        .store(true, Ordering::SeqCst);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(reply.text.contains("unit:a"), "{}", reply.text);
    assert!(
        reply.text.contains("regression write timed out"),
        "{}",
        reply.text
    );
    assert!(
        reply.text.contains("retry filing the staging regressions"),
        "{}",
        reply.text
    );
    assert!(world.git.pushes().is_empty());
    assert_eq!(world.git.tip_now(), tip);

    world
        .hub
        .landing_regression_down
        .store(false, Ordering::SeqCst);
    queue_merged_file(&world);
    let retried = world.land_as("tree-01", "local_a");

    assert_eq!(retried.exit, Exit::Success, "{}", retried.text);
    let filed = world.hub.next_landing_attribution().unwrap().unwrap();
    assert_eq!(filed.baseline.report.first_bad, tip);
    assert_eq!(world.git.pushes().len(), 1);
}

/// Holds the only landing tree for another holder, as another landing's gate or a tip round
/// does, and makes the landing's pauses free it after `free_after` seconds of waiting.
fn landing_tree_busy_for(world: &mut World, free_after: Option<f64>) {
    let tip = world.git.tip_now();
    let busy = world
        .trees
        .lease_landing("someone-else", &tip)
        .unwrap()
        .unwrap();
    let trees = world.trees.clone();
    let clock = world.clock.clone();
    let waited = std::sync::Mutex::new(0.0);
    world.landing = std::sync::Arc::new(crate::land::Landing {
        trees: world.trees.clone(),
        gate: world.gate.clone(),
        records: world.landing.records.clone(),
        express: None,
        format: None,
        pause: std::sync::Arc::new(move |seconds| {
            clock.advance(seconds);
            let mut waited = waited.lock().unwrap();
            *waited += seconds;
            if free_after.is_some_and(|after| *waited >= after) {
                let _ = trees.release_landing(&busy.tree, None);
            }
        }),
        emergency_db: None,
    });
}

#[test]
fn a_replay_waits_for_a_busy_landing_tree_instead_of_refusing_the_landing() {
    let mut world = overlapping_replay("unit:a");
    landing_tree_busy_for(&mut world, Some(60.0));
    let started = world.clock.now();

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(reply.text.contains("unit:a passed"), "{}", reply.text);
    assert_eq!(world.git.pushes().len(), 1);
    assert!(world.clock.now().seconds_since(started) >= 60.0);
}

#[test]
fn a_landing_tree_that_never_frees_ends_the_wait_with_an_incomplete_recheck() {
    let mut world = overlapping_replay("unit:a");
    landing_tree_busy_for(&mut world, None);
    let tip = world.git.tip_now();
    let started = world.clock.now();

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert_eq!(
        reply.json.as_ref().unwrap()["failures"][0]["outcome"],
        "incomplete"
    );
    assert!(
        reply.text.contains("after waiting 30 minutes"),
        "{}",
        reply.text
    );
    assert!(world.clock.now().seconds_since(started) >= 30.0 * 60.0);
    assert_eq!(world.git.tip_now(), tip);
    assert!(world.git.pushes().is_empty());
}
