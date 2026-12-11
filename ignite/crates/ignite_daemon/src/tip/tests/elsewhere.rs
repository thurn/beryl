//! A round builds a family only when this machine still has one of its checks to run.
//!
//! On a slow machine, a round used to lease a tree for each family and build the family's
//! products to list it, and only then claim its batches, by which time faster machines had
//! claimed every one. One such round spent 94 core-minutes building and ran no check. Asking
//! the hub first was not enough when the build itself took most of an hour, so the round also
//! claims the family's first batch before building it.
//!
//! A second machine of the platform also leaves a family to the machine already on it when that
//! machine can run what is left within the tip budget, so the family's products are built once.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ignite_core::gate::{GateCheck, History};
use ignite_core::score::{AreaRecord, Cost};
use ignite_core::traits::Error;

use super::*;
use crate::checks::Scoring;
use crate::testhub::SpyHub;

/// A record that puts the check within any budget, so the round records its budget.
fn scored(text: &str) -> GateCheck {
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
            areas: BTreeMap::from([(
                "src".to_owned(),
                AreaRecord {
                    runs: 20,
                    failures: 1,
                },
            )]),
            median_cost: Cost::Billions(1.0),
        }),
        family_rate: 0.01,
        family_median_cost: Cost::Billions(1.0),
        needs: Vec::new(),
        group: None,
        regression: None,
        held: false,
    }
}

/// A tip with two checks of family `unit`, one batch, whose claim `m-2` holds. Returns the tip
/// and a flag the family's batches set when they start, which is where the real work leases a
/// tree and builds and lists the family.
fn held_by_another_machine(world: &World) -> (Commit, Arc<AtomicBool>) {
    let tip = commit("bbbb000");
    world.land(&tip);
    world
        .work
        .set_checks(&tip, vec![check("a", 'a'), check("b", 'b')]);
    world.work.add_landing("tk.1", &["bbbb000"], &["src/a"]);
    *world.work.scoring.lock().unwrap() = Some(Scoring {
        areas: vec!["src".to_owned()],
        checks: vec![scored("unit:a"), scored("unit:b")],
    });
    let claim = TipClaim {
        commit: tip.clone(),
        family: "unit".to_owned(),
        batch: 0,
        machine: MachineId::new("m-2").unwrap(),
        sole: false,
    };
    assert!(world.hub.tip_claim(&claim).unwrap().granted);
    let built = Arc::new(AtomicBool::new(false));
    let flag = built.clone();
    world.work.before_batches.lock().unwrap().insert(
        "unit".to_owned(),
        Arc::new(move || flag.store(true, Ordering::SeqCst)),
    );
    (tip, built)
}

#[test]
fn a_family_whose_batches_another_machine_holds_is_not_built() {
    let world = World::new();
    let (tip, built) = held_by_another_machine(&world);

    world.verifier().verify(&world.ctx("m-1"), &tip).unwrap();

    assert!(!built.load(Ordering::SeqCst), "the family was built");
    assert!(world.work.runs().is_empty());
    let asks = world.hub.tip_claim_asks();
    assert!(
        asks.iter().all(|ask| ask.machine.as_str() == "m-2"),
        "{asks:?}"
    );
    // The checks are left to the machine that holds them, not counted as unrun.
    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert_eq!(budget.elsewhere, BTreeMap::from([("unit".to_owned(), 2)]));
    assert!(budget.unrun.is_empty(), "{:?}", budget.unrun);
}

/// A hub that cannot answer the lookup leaves the family to its claims: a batch another machine
/// claimed after the lookup is not built for, and the checks are left to that machine.
#[test]
fn a_family_claimed_after_the_lookup_is_not_built() {
    let world = World::new();
    let (tip, built) = held_by_another_machine(&world);
    let mut ctx = world.ctx("m-1");
    ctx.hub = Arc::new(SpyHub::new(world.hub.clone()).refusing(|method| {
        (method == "tip_unclaimed").then(|| Error::Unreachable("hub restarting".to_owned()))
    }));

    world.verifier().verify(&ctx, &tip).unwrap();

    assert!(!built.load(Ordering::SeqCst), "the family was built");
    assert!(world.work.runs().is_empty());
    let budget = world.hub.tip_rounds().pop().unwrap().budget.unwrap();
    assert_eq!(budget.elsewhere, BTreeMap::from([("unit".to_owned(), 2)]));
}

#[test]
fn a_hub_that_cannot_say_what_is_unclaimed_leaves_the_family_to_be_built() {
    let world = World::new();
    let tip = commit("bbbb000");
    world.land(&tip);
    world
        .work
        .set_checks(&tip, vec![check("a", 'a'), check("b", 'b')]);
    let built = Arc::new(AtomicBool::new(false));
    let flag = built.clone();
    world.work.before_batches.lock().unwrap().insert(
        "unit".to_owned(),
        Arc::new(move || flag.store(true, Ordering::SeqCst)),
    );
    let mut ctx = world.ctx("m-1");
    ctx.hub = Arc::new(SpyHub::new(world.hub.clone()).refusing(|method| {
        (method == "tip_unclaimed").then(|| Error::Unreachable("hub restarting".to_owned()))
    }));

    world.verifier().verify(&ctx, &tip).unwrap();

    assert!(built.load(Ordering::SeqCst), "the family was not built");
    assert!(!world.work.runs().is_empty());
}

/// The family's first batch is claimed before its products build, so a machine that builds
/// slowly still holds a batch to run when the build finishes.
#[test]
fn a_family_holds_its_first_batch_while_it_builds() {
    let world = World::new();
    let tip = commit("bbbb000");
    world.land(&tip);
    world
        .work
        .set_checks(&tip, vec![check("a", 'a'), check("b", 'b')]);
    let hub = world.hub.clone();
    let held = Arc::new(AtomicBool::new(false));
    let flag = held.clone();
    world.work.before_batches.lock().unwrap().insert(
        "unit".to_owned(),
        Arc::new(move || {
            let asks = hub.tip_claim_asks();
            let claimed = asks
                .iter()
                .any(|ask| ask.machine.as_str() == "m-1" && ask.family == "unit");
            flag.store(claimed, Ordering::SeqCst);
        }),
    );

    world.verifier().verify(&world.ctx("m-1"), &tip).unwrap();

    assert!(
        held.load(Ordering::SeqCst),
        "no batch was claimed before the build"
    );
    assert!(!world.work.runs().is_empty());
    // The batch claimed before the build is not asked for again when it runs.
    let asks = world.hub.tip_claim_asks();
    assert_eq!(asks.len(), 1, "{asks:?}");
}

#[test]
fn a_family_with_a_batch_left_unclaimed_is_built() {
    let world = World::new();
    let (tip, built) = held_by_another_machine(&world);
    // A third check makes the family two batches when cut by count, and m-2 holds only the
    // first.
    let mut checks = world.work.listed(&tip);
    for n in 0..ignite_core::tipround::UNMEASURED_BATCH {
        let text = format!("z{n:03}");
        checks.push(check(&text, 'c'));
    }
    world.work.set_checks(&tip, checks);
    *world.work.scoring.lock().unwrap() = None;

    world.verifier().verify(&world.ctx("m-1"), &tip).unwrap();

    assert!(built.load(Ordering::SeqCst), "the family was not built");
    assert!(!world.work.runs().is_empty());
}

/// `count` checks of family `unit`, each recorded at the hub as costing `each` CPU seconds. With
/// the test's 60-second claims, checks of 30 seconds make batches of two and checks of 100
/// seconds batches of one.
/// Each is scored within any budget, so the round records its budget.
fn costed(world: &World, count: usize, each: f64) -> Vec<TipCheck> {
    let checks: Vec<TipCheck> = (0..count)
        .map(|i| {
            let mut c = check(&format!("t{i:03}"), 'c');
            c.key.hash = InputHash::new(format!("{i:064x}")).unwrap();
            world.hub.set_check_cost(c.check.as_str(), each);
            c
        })
        .collect();
    world.work.add_landing("tk.1", &["bbbb000"], &["src/a"]);
    *world.work.scoring.lock().unwrap() = Some(Scoring {
        areas: vec!["src".to_owned()],
        checks: checks.iter().map(|c| scored(c.check.as_str())).collect(),
    });
    checks
}

/// Runs a round of `m-2` at `tip`, and a whole round of `m-1` while `m-2` builds family `unit`'s
/// products, as when both macOS verifiers see one commit. Returns how many times the family was
/// built.
fn two_verifiers(world: &World, tip: &Commit) -> usize {
    let builds = Arc::new(AtomicUsize::new(0));
    let counted = builds.clone();
    let (work, second, at) = (world.work.clone(), world.ctx("m-1"), tip.clone());
    world.work.before_batches.lock().unwrap().insert(
        "unit".to_owned(),
        Arc::new(move || {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                let mut verifier = TipVerifier::new(work.clone(), "test").with_host("jarvis");
                verifier.verify(&second, &at).unwrap();
            }
        }),
    );
    world.verifier().verify(&world.ctx("m-2"), tip).unwrap();
    builds.load(Ordering::SeqCst)
}

/// The machines that were granted a claim of family `unit` at `tip`, and the batches each holds.
fn claimed(world: &World, tip: &Commit) -> BTreeMap<String, Vec<u32>> {
    let mut claimed: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for claim in world.hub.tip_claims() {
        if claim.commit == *tip && claim.family == "unit" {
            claimed
                .entry(claim.machine.to_string())
                .or_default()
                .push(claim.batch);
        }
    }
    claimed
}

/// Both macOS verifiers built the client at most tip commits: the second claimed the batches the
/// first had not reached yet, though the first would have run them all within the tip budget.
/// Now the second leaves the family to the first, without building it.
#[test]
fn a_second_machine_leaves_a_family_the_first_can_finish_in_budget() {
    let world = World::new();
    let tip = commit("bbbb000");
    world.land(&tip);
    // Four checks of 30 seconds: two batches, 120 seconds against a 300-second budget.
    world.work.set_checks(&tip, costed(&world, 4, 30.0));

    let builds = two_verifiers(&world, &tip);

    assert_eq!(builds, 1, "the family was built on both machines");
    assert_eq!(
        claimed(&world, &tip),
        BTreeMap::from([("m-2".to_owned(), vec![0, 1])])
    );
    let rounds = world.hub.tip_rounds();
    let second = rounds
        .iter()
        .find(|round| round.machine.as_str() == "m-1")
        .and_then(|round| round.budget.clone())
        .unwrap();
    assert_eq!(second.elsewhere, BTreeMap::from([("unit".to_owned(), 4)]));
    assert!(second.unrun.is_empty(), "{:?}", second.unrun);
}

/// When what is left of a family is more than the first machine can run within the tip budget,
/// the second machine builds the family too and takes the batches the first has not reached.
#[test]
fn a_second_machine_shares_a_family_too_large_for_one_in_budget() {
    let world = World::new();
    let tip = commit("bbbb000");
    world.land(&tip);
    // Six checks of 100 seconds: six batches, 600 seconds against a 300-second budget.
    world.work.set_checks(&tip, costed(&world, 6, 100.0));

    let builds = two_verifiers(&world, &tip);

    assert_eq!(builds, 2);
    let claimed = claimed(&world, &tip);
    assert_eq!(claimed["m-2"], [0]);
    assert_eq!(claimed["m-1"], [1, 2, 3, 4, 5]);
}
