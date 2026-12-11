//! Tests of leasing landing trees for tip rounds and landings.

use std::cell::Cell;
use std::path::PathBuf;

use ignite_core::fakes::FakeClock;
use ignite_core::time::Timestamp;

use super::*;
use crate::checks::tip_test_runner;
use crate::land::TestTrees;

fn tip_work(landing_trees: usize) -> (Context, CheckTipWork) {
    let (ctx, checks) = tip_test_runner();
    let trees = TestTrees::default();
    trees
        .landing
        .lock()
        .unwrap()
        .extend((1..=landing_trees).map(|i| {
            let name = format!("landing-{i}");
            GateTree {
                tree: name.parse().unwrap(),
                path: PathBuf::from("/ignite-test-trees").join(name),
            }
        }));
    let work = CheckTipWork {
        checks,
        trees: Arc::new(trees),
        landing_trees,
        tree_wait: TreeWait::default(),
        round_tree: RoundTree::default(),
    };
    (ctx, work)
}

#[test]
fn a_tip_family_cannot_lease_the_last_free_tree_for_its_products() {
    let (ctx, work) = tip_work(2);
    let tip = ctx.git.tip("staging").unwrap();
    let products = ["deps".to_owned()];

    assert!(
        work.try_lease("tip unit", &tip, &products)
            .unwrap()
            .is_some()
    );
    assert!(work.try_lease("tip rs", &tip, &products).unwrap().is_none());
    assert!(work.trees.lease_landing("land", &tip).unwrap().is_some());
}

#[test]
fn families_in_a_tip_phase_request_their_shared_product_in_one_tree() {
    use ignite_core::fakes::FakeBuilds;

    let (mut ctx, work) = tip_work(3);
    let builds = Arc::new(FakeBuilds::default());
    ctx.builds = builds.clone();
    let tip = ctx.git.tip("staging").unwrap();
    let listing = work.checks(&ctx, &tip, ListingPhase::All).unwrap();
    let mut verifier = super::super::TipVerifier::new(Arc::new(work), "test".to_owned());
    verifier.record_listing(&listing);
    let required: Vec<_> = listing
        .checks
        .iter()
        .filter(|check| check.runnable)
        .collect();
    assert!(required.iter().any(|check| check.family == "unit"));
    assert!(required.iter().any(|check| check.family == "rs"));
    let previous = builds.requests().len();

    let (_, runs, _) = verifier
        .run_families(
            &ctx,
            &tip,
            &required,
            super::super::families::RunPhase::BeforeMaster,
        )
        .unwrap();

    assert_eq!(runs.len(), required.len());
    let requests = builds.requests();
    let trees: std::collections::BTreeSet<_> = requests[previous..]
        .iter()
        .filter(|(_, product, _)| product == "deps")
        .map(|(tree, _, _)| tree)
        .collect();
    assert_eq!(trees.len(), 1, "{requests:?}");
}

/// A tip round's second pass at a commit lists its families and reruns cached failures.
/// Those leases named no product, so they took whichever tree's checkout was nearest the
/// commit, and built the family's products again there when it was not the tree the first
/// pass built them in. Each lease now names the products, so the tree that holds them wins.
#[test]
fn listing_and_rechecks_lease_the_tree_for_their_products() {
    use ignite_core::fakes::FakeBuilds;

    let (mut ctx, work) = tip_work(3);
    let builds = Arc::new(FakeBuilds::default());
    ctx.builds = builds.clone();
    let trees = Arc::new(TestTrees::default());
    let work = CheckTipWork {
        trees: trees.clone(),
        ..work
    };
    trees
        .landing
        .lock()
        .unwrap()
        .extend((1..=3).map(|i| GateTree {
            tree: format!("landing-{i}").parse().unwrap(),
            path: PathBuf::from("/ignite-test-trees").join(format!("landing-{i}")),
        }));
    let tip = ctx.git.tip("staging").unwrap();

    work.checks(&ctx, &tip, ListingPhase::All).unwrap();
    let runs = work.run(&ctx, &tip, &["unit:a".parse().unwrap()], true, true);

    assert_eq!(runs[0].outcome, Outcome::Pass);
    let asked = trees.products.lock().unwrap().clone();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[0].contains(&"deps".to_owned()), "{asked:?}");
    assert_eq!(asked[1], ["deps".to_owned()]);
    // Both leases got the same tree, which built `deps` once.
    let requests = builds.requests();
    let deps: std::collections::BTreeSet<_> = requests
        .iter()
        .filter(|(_, product, _)| product == "deps")
        .map(|(tree, _, _)| tree.clone())
        .collect();
    assert_eq!(deps.len(), 1, "{requests:?}");
}

#[test]
fn tip_checks_run_on_a_machine_with_one_landing_tree() {
    let (ctx, work) = tip_work(1);
    let tip = ctx.git.tip("staging").unwrap();

    let runs = work.run(&ctx, &tip, &["unit:a".parse().unwrap()], false, true);

    assert_eq!(runs[0].outcome, Outcome::Pass);
    assert!(work.cached_checks(&ctx, &tip).unwrap().is_some());
}

#[test]
fn a_round_waits_for_a_busy_landing_tree() {
    let clock = FakeClock::new(Timestamp::from_millis(0));
    let asks = Cell::new(0);
    let tree = wait_for_tree(
        &clock,
        |_| {
            asks.set(asks.get() + 1);
            Ok((asks.get() == 3).then_some("landing-2"))
        },
        || clock.advance(5.0),
    );
    assert_eq!(tree.unwrap(), "landing-2");
    assert_eq!(asks.get(), 3);
}

#[test]
fn a_round_gives_up_on_a_tree_that_stays_busy() {
    let clock = FakeClock::new(Timestamp::from_millis(0));
    let naps = Cell::new(0);
    let tree: Result<&str> = wait_for_tree(
        &clock,
        |_| Ok(None),
        || {
            naps.set(naps.get() + 1);
            clock.advance(5.0);
        },
    );
    assert!(matches!(tree, Err(Error::Conflict(_))));
    assert_eq!(naps.get(), 180);
}

/// On 2026-12-09 a release candidate run held one of cygnus's two landing trees for an hour. A
/// tip round keeps one tree free for a replay recheck, so it leased nothing until it may take that
/// one too.
#[test]
fn a_tip_round_takes_its_reserved_tree_after_waiting() {
    let (ctx, round) = tip_work(2);
    let tip = ctx.git.tip("staging").unwrap();
    assert!(round.trees.lease_landing("other", &tip).unwrap().is_some());

    assert!(
        round
            .lease_after("tip unit", &tip, &[], 0.0)
            .unwrap()
            .is_none()
    );
    let waited = round.lease_after("tip unit", &tip, &[], RESERVE_WAIT_S);
    assert!(waited.unwrap().is_some());
}

/// A check that runs after `master` moves is recorded under the `tipafter` stage, which is
/// what puts `tipafter` rows in the hub's `check_run_days`, and takes no cores from the tip
/// reserve. A check that runs before the move is recorded as `tipbefore` and may use it.
#[test]
fn checks_after_master_moves_run_in_the_tipafter_stage() {
    let before = options(false, true);
    assert_eq!(before.stage, RunStage::TipBefore);
    assert!(before.reserve.is_some());

    let after = options(false, false);
    assert_eq!(after.stage, RunStage::TipAfter);
    assert!(after.reserve.is_none());
}

/// The test trees and a [`CheckTipWork`] over them that records its builds, with three
/// landing trees.
fn round_work() -> (
    Context,
    CheckTipWork,
    Arc<TestTrees>,
    Arc<ignite_core::fakes::FakeBuilds>,
) {
    let (mut ctx, work) = tip_work(0);
    let builds = Arc::new(ignite_core::fakes::FakeBuilds::default());
    ctx.builds = builds.clone();
    let trees = Arc::new(TestTrees::default());
    trees
        .landing
        .lock()
        .unwrap()
        .extend((1..=3).map(|i| GateTree {
            tree: format!("landing-{i}").parse().unwrap(),
            path: PathBuf::from("/ignite-test-trees").join(format!("landing-{i}")),
        }));
    let work = CheckTipWork {
        trees: trees.clone(),
        landing_trees: 3,
        ..work
    };
    (ctx, work, trees, builds)
}

/// A tip round freed its tree after each step. A landing that started between two steps took
/// the free tree whose checkout was nearest the tip, which was the one the round had just built
/// in, and the round's next step built the `client` product again in another tree: 171 of 611
/// tip builds of `client` from 2026-12-07 to 2026-12-10 repeated a build of the same commit on
/// the same machine. The round now keeps its tree until it ends, and every step at its commit
/// runs there.
#[test]
fn a_tip_round_reruns_in_the_tree_that_holds_its_commit_after_a_landing_leases() {
    let (ctx, work, trees, builds) = round_work();
    let tip = ctx.git.tip("staging").unwrap();
    work.begin_round(&tip);

    work.checks(&ctx, &tip, ListingPhase::All).unwrap();
    let kept = work.round_tree.kept().expect("the round keeps its tree");
    let landing = trees.lease_landing("land", &tip).unwrap().unwrap();
    assert_ne!(landing.tree, kept);
    let runs = work.run(&ctx, &tip, &["unit:a".parse().unwrap()], true, true);

    assert_eq!(runs[0].outcome, Outcome::Pass);
    let requests = builds.requests();
    let deps: std::collections::BTreeSet<_> = requests
        .iter()
        .filter(|(_, product, _)| product == "deps")
        .map(|(tree, _, _)| tree.clone())
        .collect();
    assert_eq!(deps.iter().collect::<Vec<_>>(), [&kept], "{requests:?}");
    assert!(trees.freed.lock().unwrap().is_empty());

    work.end_round();
    assert_eq!(*trees.freed.lock().unwrap(), [(kept, Some(tip))]);
    assert!(work.round_tree.kept().is_none());
}

/// Work at another commit, such as an ancestor's cached listing, frees the tree the round keeps
/// before it leases, so keeping a tree never leaves such work without one.
#[test]
fn a_tip_round_frees_its_tree_for_work_at_another_commit() {
    let (ctx, work, trees, _) = round_work();
    let tip = ctx.git.tip("staging").unwrap();
    let ancestor = Commit::new("1".repeat(40)).unwrap();
    work.begin_round(&tip);
    work.checks(&ctx, &tip, ListingPhase::All).unwrap();
    let kept = work.round_tree.kept().unwrap();
    trees.lease_landing("land", &tip).unwrap().unwrap();

    assert!(work.cached_checks(&ctx, &ancestor).unwrap().is_some());

    assert!(work.round_tree.kept().is_none());
    assert_eq!(trees.freed.lock().unwrap()[0], (kept, Some(tip)));
}

/// A phase's families share the round's tree and hand it back to the round when they finish.
#[test]
fn a_tip_phase_runs_in_the_tree_the_round_keeps() {
    let (ctx, work, trees, _) = round_work();
    let tip = ctx.git.tip("staging").unwrap();
    work.begin_round(&tip);
    work.checks(&ctx, &tip, ListingPhase::All).unwrap();
    let kept = work.round_tree.kept().unwrap();

    let batch = work
        .lease_batch_tree(&ctx, &tip, &["unit".to_owned()])
        .unwrap()
        .unwrap();
    assert_eq!(batch.id(), &kept);
    drop(batch);

    assert_eq!(work.round_tree.kept(), Some(kept));
    assert!(trees.freed.lock().unwrap().is_empty());
    assert_eq!(trees.leased.lock().unwrap().len(), 1);
}
