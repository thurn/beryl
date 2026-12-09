//! Tests of leasing landing trees for tip rounds, landings and candidate runs.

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
        class: Class::Tip,
        keep_free: CheckTipWork::tip_keep_free(landing_trees),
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
        TreeWait::GiveUp,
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
        TreeWait::GiveUp,
        |_| Ok(None),
        || {
            naps.set(naps.get() + 1);
            clock.advance(5.0);
        },
    );
    assert!(matches!(tree, Err(Error::Conflict(_))));
    assert_eq!(naps.get(), 180);
}

/// A candidate at `batch` class held two of a machine's three landing trees, and a tip
/// round could not lease the third without its replay reserve, so `master` stopped moving.
#[test]
fn a_candidate_leaves_a_tree_for_a_tip_round_on_a_three_tree_machine() {
    let (ctx, round) = tip_work(3);
    let candidate = CheckTipWork {
        checks: round.checks.clone(),
        trees: round.trees.clone(),
        landing_trees: 3,
        class: Class::Batch,
        keep_free: CheckTipWork::candidate_keep_free(3),
    };
    let tip = ctx.git.tip("staging").unwrap();
    let products = ["deps".to_owned()];

    assert_eq!(candidate.parallel(), 1);
    let first = candidate.try_lease("candidate unit", &tip, &products);
    assert!(first.unwrap().is_some());
    let second = candidate.try_lease("candidate rs", &tip, &products);
    assert!(second.unwrap().is_none());
    assert!(
        round
            .try_lease("tip unit", &tip, &products)
            .unwrap()
            .is_some()
    );
}

/// A candidate's wait for a tree is not urgent: it outlasts a tip round's limit and ends
/// only when a tree comes free or the verb is stopped.
#[test]
fn a_candidate_waits_past_the_tip_round_limit_for_a_tree() {
    let clock = FakeClock::new(Timestamp::from_millis(0));
    let asks = Cell::new(0);
    let tree = wait_for_tree(
        &clock,
        TreeWait::UntilStopped,
        |_| {
            asks.set(asks.get() + 1);
            Ok((asks.get() == 1000).then_some("landing-3"))
        },
        || clock.advance(5.0),
    );
    assert_eq!(tree.unwrap(), "landing-3");
    assert!(clock.now().seconds_since(Timestamp::from_millis(0)) > TREE_WAIT_S);
}

/// On 2026-12-09 a candidate held one of cygnus's two landing trees for an hour. A tip round
/// keeps one tree free for a replay recheck, so it leased nothing until it may take that one too.
/// A candidate never takes the tree it leaves free, however long it waits.
#[test]
fn a_tip_round_takes_its_reserved_tree_after_waiting() {
    let (ctx, round) = tip_work(2);
    let candidate = CheckTipWork {
        checks: round.checks.clone(),
        trees: round.trees.clone(),
        landing_trees: 2,
        class: Class::Batch,
        keep_free: CheckTipWork::candidate_keep_free(2),
    };
    let tip = ctx.git.tip("staging").unwrap();
    let held = candidate.lease_after("candidate", &tip, &[], 0.0).unwrap();
    assert!(held.is_some());

    let late = 10.0 * RESERVE_WAIT_S;
    assert!(
        candidate
            .lease_after("candidate rs", &tip, &[], late)
            .unwrap()
            .is_none()
    );
    assert!(
        round
            .lease_after("tip unit", &tip, &[], 0.0)
            .unwrap()
            .is_none()
    );
    let waited = round.lease_after("tip unit", &tip, &[], RESERVE_WAIT_S);
    assert!(waited.unwrap().is_some());
}
