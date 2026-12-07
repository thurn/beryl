//! A machine much slower than the fastest free machine with its system hands a culprit search
//! to that machine instead of running it, and a machine nearly as fast searches itself.

use ignite_core::machine_speed::Speed;
use ignite_core::protocol::hub::CulpritSearcher;

use super::*;

/// A tip `ffff000` where `a` fails, with two candidate landings that changed its input.
fn failing_world() -> (World, Context, Commit, TipCheck) {
    let world = World::new();
    let ctx = world.ctx("m-2");
    for sha in ["cccc000", "ffff000"] {
        world.work.add_commit(sha, &["src/a/lib.rs"]);
    }
    let tip = commit("ffff000");
    world.land(&tip);
    let failing = check("a", 'a');
    world.work.set_checks(&tip, vec![failing.clone()]);
    world.work.set_outcome(&tip, &failing.check, Outcome::Fail);
    world
        .work
        .set_outcome(&commit("cccc000"), &failing.check, Outcome::Pass);
    (world, ctx, tip, failing)
}

#[test]
fn a_slow_machine_reports_the_failure_and_leaves_the_search_to_a_faster_one() {
    let (world, ctx, tip, failing) = failing_world();
    let jarvis = CulpritSearcher {
        machine: "jarvis".to_owned(),
        speed: Speed::ONE,
        here: Speed::try_from(0.4).unwrap(),
    };
    world.hub.set_culprit_searcher(Some(jarvis.clone()));

    world.verifier().verify(&ctx, &tip).unwrap();

    // Only the tip's own run: no probe ran here.
    let runs: Vec<Commit> = world.work.runs().into_iter().map(|run| run.1).collect();
    assert_eq!(runs, vec![tip.clone()]);
    let handoffs = world.hub.handoffs();
    let [handoff] = handoffs.as_slice() else {
        panic!("expected one handed-off search, got {handoffs:?}");
    };
    assert_eq!(handoff.inputs.as_slice(), failing.inputs.as_ref());
    let report = &handoff.report;
    assert_eq!(
        report.search,
        Some(CulpritSearch::NotRun { why: jarvis.why() })
    );
    assert_eq!(
        (&report.last_good, &report.first_bad),
        (&commit("aaaa000"), &tip)
    );
    assert!(jarvis.why().contains("jarvis"), "{}", jarvis.why());
}

#[test]
fn a_machine_the_hub_names_no_faster_searcher_for_searches_itself() {
    let (world, ctx, tip, _) = failing_world();

    world.verifier().verify(&ctx, &tip).unwrap();

    assert!(world.hub.handoffs().is_empty());
    let report = &world.hub.regressions()[0];
    assert_eq!(report.search, Some(CulpritSearch::Bisected { runs: 1 }));
    assert_eq!(report.first_bad, tip);
}

/// With `[rules] defer_unproven`, a failure with no record of a real defect is filed at once
/// through the pooled search, so upkeep can switch it off without waiting for a search here.
#[test]
fn an_unproven_failure_is_filed_for_the_pool_before_any_search() {
    let (world, mut ctx, tip, failing) = failing_world();
    ctx.config.rules.defer_unproven = true;

    world.verifier().verify(&ctx, &tip).unwrap();

    let runs: Vec<Commit> = world.work.runs().into_iter().map(|run| run.1).collect();
    assert_eq!(runs, vec![tip.clone()], "no probe ran here");
    // The fake files a handed-off report as a regression too: only that one report.
    assert_eq!(world.hub.regressions().len(), 1);
    let handoffs = world.hub.handoffs();
    let [handoff] = handoffs.as_slice() else {
        panic!("expected one handed-off search, got {handoffs:?}");
    };
    assert_eq!(handoff.inputs.as_slice(), failing.inputs.as_ref());
    assert_eq!(
        handoff.report.search,
        Some(CulpritSearch::NotRun {
            why: crate::tip::defer::WHY.to_owned()
        })
    );
    assert_eq!(
        (&handoff.report.last_good, &handoff.report.first_bad),
        (&commit("aaaa000"), &tip)
    );
}

/// A check with a recorded product catch keeps its search here, where a revert is possible.
#[test]
fn a_proven_failure_is_still_searched_here() {
    let (world, mut ctx, tip, failing) = failing_world();
    ctx.config.rules.defer_unproven = true;
    world.work.set_proven(&failing.check);

    world.verifier().verify(&ctx, &tip).unwrap();

    assert!(world.hub.handoffs().is_empty());
    assert_eq!(
        world.hub.regressions()[0].search,
        Some(CulpritSearch::Bisected { runs: 1 })
    );
}
