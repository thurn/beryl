//! A culprit search over a range that no landing explains runs the check at the last good
//! commit before it blames the oldest landing. On 2026-12-09 three engine checks already failed
//! at that commit, and the search blamed a landing that changed only two of Ignite's own tests.
//! Any search that narrows to one landing by running the check also runs it, uncached, at the
//! commit before that landing.

use super::*;

/// A tip `dddd000` where `a` fails, after three landings that change none of its inputs, with
/// the check failing at the end of each of them.
fn unexplained_world() -> (World, Context, Commit, TipCheck) {
    let world = World::new();
    let ctx = world.ctx("m-1");
    world.work.add_landing("tk.1", &["bbbb000"], &["docs/x"]);
    world.work.add_landing("tk.2", &["cccc000"], &["docs/y"]);
    world.work.add_landing("tk.3", &["dddd000"], &["docs/z"]);
    let tip = commit("dddd000");
    world.land(&tip);
    let failing = check("a", 'a');
    world.work.set_checks(&tip, vec![failing.clone()]);
    for at in ["bbbb000", "cccc000", "dddd000"] {
        world
            .work
            .set_outcome(&commit(at), &failing.check, Outcome::Fail);
    }
    (world, ctx, tip, failing)
}

fn run_commits(world: &World) -> Vec<Commit> {
    world.work.runs().into_iter().map(|run| run.1).collect()
}

#[test]
fn a_failure_older_than_the_range_blames_no_landing() {
    let (world, ctx, tip, failing) = unexplained_world();
    let good = world.master();
    world.work.set_outcome(&good, &failing.check, Outcome::Fail);

    world.verifier().verify(&ctx, &tip).unwrap();

    let report = &world.hub.regressions()[0];
    assert_eq!(report.caused_by, None);
    assert!(report.suspects.is_empty(), "{:?}", report.suspects);
    let Some(CulpritSearch::EndedEarly {
        runs,
        candidates: 0,
        why,
    }) = &report.search
    else {
        panic!("{:?}", report.search);
    };
    assert_eq!(*runs, 2);
    assert_eq!(
        *why,
        format!(
            "the check also fails at the last good commit {good}, so the cause is older than \
             this range or lies outside the repository"
        )
    );
    let words = report.search.as_ref().unwrap().words();
    assert!(
        words.contains("no landing between the commits below"),
        "{words}"
    );
    // The tip's own run, one run that narrows to the oldest landing, then one at `good`.
    assert_eq!(run_commits(&world), vec![tip, commit("bbbb000"), good]);
}

#[test]
fn a_pass_at_the_last_good_commit_still_blames_the_oldest_landing() {
    let (world, ctx, tip, _) = unexplained_world();
    let good = world.master();

    world.verifier().verify(&ctx, &tip).unwrap();

    let report = &world.hub.regressions()[0];
    assert_eq!(report.caused_by, Some(ticket("tk.1")));
    assert_eq!(report.last_good, good);
    assert_eq!(report.search, Some(CulpritSearch::Bisected { runs: 2 }));
    assert_eq!(run_commits(&world).last(), Some(&good));
    assert!(
        !report.output.contains("not confirmed"),
        "{}",
        report.output
    );
}

#[test]
fn an_incomplete_run_at_the_last_good_commit_keeps_the_culprit_and_says_so() {
    let (world, ctx, tip, failing) = unexplained_world();
    let good = world.master();
    world
        .work
        .set_outcome(&good, &failing.check, Outcome::Incomplete);

    world.verifier().verify(&ctx, &tip).unwrap();

    let report = &world.hub.regressions()[0];
    assert_eq!(report.caused_by, Some(ticket("tk.1")));
    assert!(
        report.output.starts_with(&format!(
            "The check was not confirmed to pass at the last good commit, because the run at \
             {good} was incomplete."
        )),
        "{}",
        report.output
    );
}

/// A landing that changed the check's inputs explains the failure, so the search runs nothing
/// at the last good commit.
#[test]
fn a_landing_that_changed_the_inputs_needs_no_run_at_the_last_good_commit() {
    let world = World::new();
    let ctx = world.ctx("m-1");
    world
        .work
        .add_landing("tk.1", &["bbbb000"], &["src/a/lib.rs"]);
    world.work.add_landing("tk.2", &["cccc000"], &["docs/y"]);
    let tip = commit("cccc000");
    world.land(&tip);
    let failing = check("a", 'a');
    world.work.set_checks(&tip, vec![failing.clone()]);
    world.work.set_outcome(&tip, &failing.check, Outcome::Fail);

    world.verifier().verify(&ctx, &tip).unwrap();

    let report = &world.hub.regressions()[0];
    assert_eq!(report.caused_by, Some(ticket("tk.1")));
    assert_eq!(report.search, Some(CulpritSearch::OneCandidate));
    assert_eq!(run_commits(&world), vec![tip]);
}

/// On 2026-12-11 three searches named a landing that broke none of their checks, because the
/// pass that bounded them at the commit before it was a result cached for an input hash an
/// older commit shared. A bisection now runs the check there again, ignoring the cache, and
/// names no culprit when that run fails.
#[test]
fn a_cached_pass_before_the_culprit_that_fails_uncached_names_no_culprit() {
    let world = World::new();
    let ctx = world.ctx("m-1");
    world
        .work
        .add_landing("tk.1", &["bbbb000"], &["src/a/one.rs"]);
    world
        .work
        .add_landing("tk.2", &["cccc000"], &["src/a/two.rs"]);
    world
        .work
        .add_landing("tk.3", &["dddd000"], &["src/a/three.rs"]);
    let tip = commit("dddd000");
    world.land(&tip);
    let failing = check("a", 'a');
    world.work.set_checks(&tip, vec![failing.clone()]);
    for at in ["bbbb000", "cccc000", "dddd000"] {
        world
            .work
            .set_outcome(&commit(at), &failing.check, Outcome::Fail);
    }
    let middle = commit("bbbb000");
    world
        .work
        .set_cached_outcome(&middle, &failing.check, Outcome::Pass);

    world.verifier().verify(&ctx, &tip).unwrap();

    let report = &world.hub.regressions()[0];
    assert_eq!(report.caused_by, None);
    assert!(report.suspects.is_empty(), "{:?}", report.suspects);
    assert_eq!(report.last_good, world.master());
    assert_eq!(report.first_bad, middle);
    let Some(CulpritSearch::EndedEarly {
        runs: 3,
        candidates: 1,
        why,
    }) = &report.search
    else {
        panic!("{:?}", report.search);
    };
    assert_eq!(
        *why,
        format!(
            "the check fails at {middle}, the commit before the named culprit, in a run that \
             ignored cached results"
        )
    );
    // The tip's own run, a cached pass at the middle commit and a failure after it that would
    // have blamed `tk.2`, then an uncached run at the middle commit.
    let runs: Vec<(Commit, bool)> = world
        .work
        .runs()
        .into_iter()
        .map(|run| (run.1, run.3))
        .collect();
    assert_eq!(
        runs,
        vec![
            (tip, false),
            (middle.clone(), false),
            (commit("cccc000"), false),
            (middle, true)
        ]
    );
}

/// A bisection whose uncached run before the culprit passes names the culprit as before.
#[test]
fn an_uncached_pass_before_the_culprit_names_it() {
    let world = World::new();
    let ctx = world.ctx("m-1");
    world
        .work
        .add_landing("tk.1", &["bbbb000"], &["src/a/one.rs"]);
    world
        .work
        .add_landing("tk.2", &["cccc000"], &["src/a/two.rs"]);
    world
        .work
        .add_landing("tk.3", &["dddd000"], &["src/a/three.rs"]);
    let tip = commit("dddd000");
    world.land(&tip);
    let failing = check("a", 'a');
    world.work.set_checks(&tip, vec![failing.clone()]);
    world.work.set_outcome(&tip, &failing.check, Outcome::Fail);

    world.verifier().verify(&ctx, &tip).unwrap();

    let report = &world.hub.regressions()[0];
    assert_eq!(report.caused_by, Some(ticket("tk.3")));
    assert_eq!(report.last_good, commit("cccc000"));
    assert_eq!(report.search, Some(CulpritSearch::Bisected { runs: 3 }));
    let last = world.work.runs().pop().unwrap();
    assert_eq!((last.1, last.3), (commit("cccc000"), true));
}
