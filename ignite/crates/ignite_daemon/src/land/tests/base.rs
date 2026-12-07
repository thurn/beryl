//! A gate that fails on a check which already fails at the tip the landing was rebased onto:
//! the landing compares the check there, from the cache or by running it, and lands with the
//! check known to fail only when it fails there too.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use ignite_core::config::LandMode;
use ignite_core::protocol::Outcome;
use ignite_core::protocol::client::Exit;
use ignite_core::traits::Hub;

use super::fakes::{key, store};
use super::{World, world_with_checks};
use crate::land::attribution::AttributionVerb;
use crate::server::Verb;

/// A world whose `unit:both` reads `a.txt` and `b.txt` and fails where `file` holds `text`.
fn broken(file: &'static str, text: &'static str) -> World {
    let world = world_with_checks(vec![
        ("unit:both", vec!["a.txt", "b.txt"]),
        ("unit:c", vec!["c.txt"]),
    ]);
    world
        .gate
        .broken_by
        .lock()
        .unwrap()
        .push(("unit:both", file, text));
    world
}

const LANDING_TREE: &str = "/ignite-test-trees/landing-1";

/// Caches `outcome` for `unit:both` at the tip, as a run there would have.
fn cache_at_tip(world: &World, outcome: Outcome) {
    let path = Path::new(LANDING_TREE);
    world.git.check_out(path, &world.git.tip_now());
    let key = key(&world.ctx, path, "unit:both", &["a.txt", "b.txt"]);
    store(&world.ctx, &key, outcome);
}

fn checks_runs(world: &World) -> Vec<(PathBuf, Vec<String>)> {
    world.gate.checks_runs.lock().unwrap().clone()
}

/// Another landing broke `unit:both` through `b.txt`, and this ticket edits `a.txt`, so the
/// check's input hash differs between the tip and the landing and the tip has no result.
#[test]
fn a_check_that_fails_at_the_tip_too_is_known_failing_and_its_regression_is_filed() {
    let world = broken("b.txt", "broken");
    world.git.land_other(&[("b.txt", "broken")]);
    let tip = world.git.tip_now();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(
        reply.text.contains(
            "known    1 check left out as known-failing: they fail at the tip too: unit:both (tk.1)"
        ),
        "{}",
        reply.text
    );
    let regressions = world.hub.hub.regressions();
    assert_eq!(regressions.len(), 1, "{regressions:?}");
    assert_eq!(regressions[0].check.as_str(), "unit:both");
    assert_eq!(regressions[0].first_bad, tip);
    // The hub records why tip verification missed a check that a landing found failing.
    assert_eq!(
        regressions[0].found_by,
        ignite_core::protocol::hub::FoundBy::Landing
    );
    assert_eq!(
        checks_runs(&world),
        [(PathBuf::from(LANDING_TREE), vec!["unit:both".to_owned()])]
    );
    assert_eq!(world.git.pushes().len(), 1);
}

#[test]
fn a_landing_uses_the_hub_regression_while_the_historical_probe_is_blocked() {
    let world = broken("b.txt", "broken");
    world.enable_regression_routes();
    world.add_landing_tree("landing-2");
    let verified = world.git.tip_now();
    world
        .git
        .repo
        .lock()
        .unwrap()
        .other_tips
        .insert("master".to_owned(), verified.clone());
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    world.hold("tree-02", "t.2", "local_b", &[("c.txt", "another edit")]);
    world.git.land_other(&[("b.txt", "still passes")]);
    let historical_pass = world.git.tip_now();
    world.git.land_other(&[("b.txt", "broken")]);
    let baseline = world.git.tip_now();

    let first = world.land_as("tree-01", "local_a");
    assert_eq!(first.exit, Exit::Success, "{}", first.text);
    let pending = world.hub.next_landing_attribution().unwrap().unwrap();
    assert_eq!(pending.baseline.report.first_bad, baseline);
    assert_eq!(pending.baseline.report.last_good, verified);
    assert!(pending.baseline.report.search.is_none());
    let open = world.hub.open_regressions().unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].ticket, pending.ticket);
    assert_eq!(open[0].check.as_str(), "unit:both");
    let checks_before_probe = checks_runs(&world);
    assert_eq!(checks_before_probe.len(), 1);

    let request = AttributionVerb::request(&world.ctx, &pending).unwrap();
    let verb = AttributionVerb {
        landing: world.landing.clone(),
        landing_trees: 2,
    };
    let (probe_event, events) = mpsc::channel();
    let probe_started = probe_event.clone();
    let (resume, blocked) = mpsc::channel();
    *world.gate.on_historical_check.lock().unwrap() = Some(Box::new(move || {
        probe_started.send(true).unwrap();
        let _ = blocked.recv();
    }));
    std::thread::scope(|scope| {
        let ctx = &world.ctx;
        let search = scope.spawn(move || {
            let reply = verb.run(ctx, &request);
            let _ = probe_event.send(false);
            reply
        });
        let resume = resume;
        assert!(
            events.recv().unwrap(),
            "the search must run a historical check"
        );
        let unrelated = world.land_as("tree-02", "local_b");
        assert_eq!(unrelated.exit, Exit::Success, "{}", unrelated.text);
        assert!(
            unrelated.text.contains(pending.ticket.as_str()),
            "{}",
            unrelated.text
        );
        assert_eq!(world.git.pushes().len(), 2);
        assert_eq!(checks_runs(&world), checks_before_probe);
        assert_eq!(
            world.hub.next_landing_attribution().unwrap(),
            Some(pending.clone())
        );

        resume.send(()).unwrap();
        let reply = search.join().unwrap();
        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    });
    assert_eq!(world.hub.next_landing_attribution().unwrap(), None);
    let db = world.hub.regression_db.lock().unwrap();
    let db = db.as_ref().unwrap();
    let comments = ignite_store::hub::tickets::comments(db, pending.ticket.as_str()).unwrap();
    assert!(comments.iter().any(|comment| {
        comment
            .text
            .contains("The culprit search for unit:both finished.")
            && comment.text.contains(historical_pass.as_str())
    }));
}

#[test]
fn a_fix_landed_during_the_gate_prevents_a_report_against_the_old_tip() {
    for mode in [LandMode::Strict, LandMode::Verdict] {
        let mut world = broken("b.txt", "broken");
        world.ctx.config.land.mode = mode;
        world.git.land_other(&[("b.txt", "broken")]);
        world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);

        let git = world.git.clone();
        world.queue_hook(move || git.land_other(&[("b.txt", "fixed")]));

        let reply = world.land_as("tree-01", "local_a");

        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
        assert!(world.hub.hub.regressions().is_empty());
        assert_eq!(world.git.pushes().len(), 1);
    }
}

#[test]
fn an_unrelated_landing_during_the_gate_still_files_and_excuses_the_baseline_failure() {
    for mode in [LandMode::Strict, LandMode::Verdict] {
        let mut world = broken("b.txt", "broken");
        world.ctx.config.land.mode = mode;
        world.git.land_other(&[("b.txt", "broken")]);
        world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);

        let git = world.git.clone();
        world.queue_hook(move || git.land_other(&[("c.txt", "unrelated")]));

        let reply = world.land_as("tree-01", "local_a");

        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
        assert_eq!(world.hub.hub.regressions().len(), 1);
        assert_eq!(world.hub.hub.regressions()[0].check.as_str(), "unit:both");
        assert_eq!(world.git.pushes().len(), 1);
    }
}

#[test]
fn a_moved_tip_that_touches_a_failing_input_carries_unaffected_passing_families() {
    for mode in [LandMode::Strict, LandMode::Verdict] {
        let mut world = world_with_checks(vec![
            ("unit:both", vec!["a.txt", "b.txt"]),
            ("other:ok", vec!["d.txt"]),
        ]);
        world
            .gate
            .broken_by
            .lock()
            .unwrap()
            .push(("unit:both", "b.txt", "broken"));
        world.ctx.config.land.mode = mode;
        world.git.land_other(&[("b.txt", "broken")]);
        world.hold(
            "tree-01",
            "t.1",
            "local_a",
            &[("a.txt", "mine"), ("d.txt", "mine")],
        );

        let git = world.git.clone();
        world.queue_hook(move || git.land_other(&[("b.txt", "fixed")]));

        let reply = world.land_as("tree-01", "local_a");

        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
        assert!(world.hub.hub.regressions().is_empty());
        assert_eq!(world.git.pushes().len(), 1);
        // After rebasing over the fix to `b.txt`, the unaffected `other` family is carried over
        // instead of re-running from scratch.
        assert!(
            reply.text.contains("carried  1 family"),
            "expected `other` to be carried across the baseline rebase:\n{}",
            reply.text
        );
    }
}

#[test]
fn a_failure_cached_at_the_tip_makes_the_check_known_failing_without_running_it_there() {
    let world = broken("b.txt", "broken");
    world.git.land_other(&[("b.txt", "broken")]);
    cache_at_tip(&world, Outcome::Fail);
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(reply.text.contains("unit:both (tk.1)"), "{}", reply.text);
    assert_eq!(world.hub.hub.regressions().len(), 1);
    assert_eq!(
        checks_runs(&world),
        [(PathBuf::from(LANDING_TREE), Vec::new())]
    );
}

#[test]
fn a_check_that_passes_at_the_tip_still_refuses_the_landing() {
    let world = broken("a.txt", "mine");
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(reply.text.contains("unit:both passes at"), "{}", reply.text);
    assert!(
        reply.text.contains("so the failure is this change's"),
        "{}",
        reply.text
    );
    assert!(world.hub.hub.regressions().is_empty());
    assert_eq!(
        checks_runs(&world),
        [(PathBuf::from(LANDING_TREE), vec!["unit:both".to_owned()])]
    );
    assert!(world.git.pushes().is_empty());
}

#[test]
fn a_pass_cached_at_the_tip_refuses_the_landing_without_running_the_check_there() {
    let world = broken("a.txt", "mine");
    cache_at_tip(&world, Outcome::Pass);
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(reply.text.contains("unit:both passes at"), "{}", reply.text);
    assert!(world.hub.hub.regressions().is_empty());
    assert_eq!(
        checks_runs(&world),
        [(PathBuf::from(LANDING_TREE), Vec::new())]
    );
}

#[test]
fn an_inconclusive_baseline_keeps_the_failure_unexcused() {
    let world = broken("a.txt", "mine");
    cache_at_tip(&world, Outcome::Incomplete);
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(
        reply
            .text
            .contains("unit:both has no conclusive result at the base"),
        "{}",
        reply.text
    );
    assert!(world.hub.hub.regressions().is_empty());
    assert!(world.git.pushes().is_empty());
}

/// The landing gates in the machine's only landing tree, so it checks the tip out there for the
/// comparison and the rebased commit again before the gate runs once more.
#[test]
fn with_no_free_landing_tree_the_landing_compares_in_its_own_and_moves_it_back() {
    let world = broken("b.txt", "broken");
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    world.git.land_other(&[("b.txt", "broken")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(reply.text.contains("unit:both (tk.1)"), "{}", reply.text);
    assert_eq!(
        checks_runs(&world),
        [(PathBuf::from(LANDING_TREE), vec!["unit:both".to_owned()])]
    );
    let pushes = world.git.pushes();
    assert_eq!(pushes.len(), 1);
    let checked_out = world.git.repo.lock().unwrap().checked_out[Path::new(LANDING_TREE)].clone();
    assert_eq!(checked_out, pushes[0].1);
}

#[test]
fn an_incomplete_check_at_an_older_base_rebases_onto_staging_and_lands() {
    let mut world = world_with_checks(vec![
        ("unit:both", vec!["a.txt", "b.txt"]),
        ("other:ok", vec!["d.txt"]),
    ]);
    world.ctx.config.land.mode = LandMode::Verdict;
    world
        .gate
        .incomplete_by
        .lock()
        .unwrap()
        .push(("unit:both", "b.txt", "no-calibration"));
    world.git.land_other(&[("b.txt", "no-calibration")]);
    world.hold(
        "tree-01",
        "t.1",
        "local_a",
        &[("a.txt", "mine"), ("d.txt", "mine")],
    );
    world.git.land_other(&[("b.txt", "fixed")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(world.hub.hub.regressions().is_empty());
    assert_eq!(world.git.pushes().len(), 1);
    assert!(
        reply.text.contains("carried  1 family"),
        "expected unaffected `other` family to be carried after rebasing:\n{}",
        reply.text
    );
    assert_eq!(world.gate.passes.lock().unwrap().len(), 2);
}

#[test]
fn an_incomplete_family_at_an_older_base_rebases_onto_staging_and_lands() {
    let mut world = world_with_checks(vec![("unit:both", vec!["a.txt", "b.txt"])]);
    world.ctx.config.land.mode = LandMode::Verdict;
    world
        .gate
        .incomplete_family_by
        .lock()
        .unwrap()
        .push(("unit", "b.txt", "bad-list"));
    world.git.land_other(&[("b.txt", "bad-list")]);
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    world.git.land_other(&[("b.txt", "fixed")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(world.hub.hub.regressions().is_empty());
    assert_eq!(world.git.pushes().len(), 1);
    assert_eq!(world.gate.passes.lock().unwrap().len(), 2);
}

#[test]
fn an_incomplete_check_still_incomplete_at_staging_refuses_after_rebasing() {
    let mut world = world_with_checks(vec![
        ("unit:both", vec!["a.txt", "b.txt"]),
        ("unit:c", vec!["c.txt"]),
    ]);
    world.ctx.config.land.mode = LandMode::Verdict;
    world
        .gate
        .incomplete_by
        .lock()
        .unwrap()
        .push(("unit:both", "b.txt", "no-calibration"));
    world.git.land_other(&[("b.txt", "no-calibration")]);
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    world.git.land_other(&[("c.txt", "unrelated")]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(world.hub.hub.regressions().is_empty());
    assert!(world.git.pushes().is_empty());
    assert_eq!(world.gate.passes.lock().unwrap().len(), 2);
}
