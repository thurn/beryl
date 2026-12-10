//! Overdue families past the tip budget (`RunPhase::Owed`): guaranteed forward progress past
//! newer `staging` tips without pinning a verifier for hours.

use ignite_core::tipround::{
    DeferredPlatform, PlatformVerification, TipCoverage, UNMEASURED_BATCH,
};
use ignite_core::traits::Clock;

use super::*;
use crate::tip::families::OWED_SLICE_S;

fn windows_check(family: &str, text: &str, hash: char) -> TipCheck {
    let mut check = named_check(family, text, hash);
    check.key.platform = Some(Os::Windows);
    check
}

/// Builds a two-batch overdue family (`UNMEASURED_BATCH + 1` checks) plus one within-budget
/// check and one non-overdue after-budget check on `Os::Windows`.
fn overdue_batch_world() -> (
    World,
    Context,
    Commit,
    TipCheck,
    Vec<TipCheck>,
    TipCheck,
    ignite_core::time::Timestamp,
) {
    let world = World::new();
    let master = world.master();
    let mut ctx = world.ctx("m-2");
    ctx.config.tip.seconds = 150.0 / DEFAULT_TIP_RATE;

    let within = windows_check("unit", "a", 'a');
    let owed: Vec<TipCheck> = (0..=UNMEASURED_BATCH)
        .map(|i| {
            let mut check = windows_check("owed", &format!("c{i:03}"), 'b');
            check.key.hash = InputHash::new(format!("{i:064x}")).unwrap();
            check
        })
        .collect();
    let rest = windows_check("other", "z", 'c');

    let mut checks = vec![scored(within.check.as_str(), 9)];
    checks.extend(owed.iter().map(|c| scored(c.check.as_str(), 0)));
    checks.push(scored(rest.check.as_str(), 0));
    *world.work.scoring.lock().unwrap() = Some(Scoring {
        areas: vec!["src".to_owned()],
        checks,
    });

    let tip = commit("bbbb000");
    world.work.add_landing("tk.33", &["bbbb000"], &["src/b"]);
    world.land(&tip);
    let mut all = vec![within.clone()];
    all.extend(owed.iter().cloned());
    all.push(rest.clone());
    world.work.set_checks(&tip, all);

    let owed_since = world.clock.now();
    world.hub.set_tip_coverage(TipCoverage {
        platforms: [(
            Os::Windows,
            PlatformVerification {
                through: master.clone(),
                deferred: Some(DeferredPlatform {
                    since: master,
                    last_good: world.master(),
                    families: ["owed".to_owned()].into(),
                    owed_since: [("owed".to_owned(), owed_since)].into(),
                    swept: std::collections::BTreeMap::new(),
                }),
            },
        )]
        .into(),
        ..TipCoverage::default()
    });
    world.clock.advance(25.0 * 3600.0);

    (world, ctx, tip, within, owed, rest, owed_since)
}

/// A family the platform has owed for a day runs past the budget even when a newer tip arrives,
/// up to its per-round slice cap. Families too expensive for the budget were otherwise cut short
/// by every landing: on 2026-12-03 six macOS families had been owed for two days and about 477
/// landings. A family owed for less than a day is still left to the newer tip.
#[test]
fn a_family_owed_for_a_day_runs_past_a_newer_tip() {
    for overdue in [true, false] {
        let world = World::new();
        let master = world.master();
        let mut ctx = world.ctx("m-2");
        ctx.config.tip.seconds = 150.0 / DEFAULT_TIP_RATE;
        let (within, owed) = (
            windows_check("unit", "a", 'a'),
            windows_check("owed", "b", 'b'),
        );
        *world.work.scoring.lock().unwrap() = Some(Scoring {
            areas: vec!["src".to_owned()],
            checks: vec![
                scored(within.check.as_str(), 9),
                scored(owed.check.as_str(), 0),
            ],
        });
        world.work.add_landing("tk.33", &["bbbb000"], &["src/b"]);
        let tip = commit("bbbb000");
        world.land(&tip);
        world
            .work
            .set_checks(&tip, vec![within.clone(), owed.clone()]);
        world.hub.set_tip_coverage(TipCoverage {
            platforms: [(
                Os::Windows,
                PlatformVerification {
                    through: master.clone(),
                    deferred: Some(DeferredPlatform {
                        since: master.clone(),
                        last_good: master.clone(),
                        families: ["owed".to_owned()].into(),
                        owed_since: [("owed".to_owned(), world.clock.now())].into(),
                        swept: std::collections::BTreeMap::new(),
                    }),
                },
            )]
            .into(),
            ..TipCoverage::default()
        });
        let hours = if overdue { 25.0 } else { 23.0 };
        world.clock.advance(hours * 3600.0);
        let git = world.git.clone();
        let moved = tip.clone();
        world.work.before_batches.lock().unwrap().insert(
            "owed".to_owned(),
            Arc::new(move || {
                if git.tip("master").unwrap() == moved {
                    git.set_tip("staging", commit("cccc000"));
                }
            }),
        );

        world
            .verifier()
            .with_host("windows")
            .verify(&ctx, &tip)
            .unwrap();

        assert_eq!(world.master(), tip);
        let mut expected = vec![(vec![within.check.to_string()], master.clone())];
        if overdue {
            expected.push((vec![owed.check.to_string()], tip.clone()));
        }
        assert_eq!(ran_with_master(&world), expected, "overdue: {overdue}");
        let warnings: Vec<String> = world
            .hub
            .tip_coverage()
            .unwrap()
            .warnings(world.clock.now())
            .collect();
        if overdue {
            assert_eq!(warnings, Vec::<String>::new());
        } else {
            assert_eq!(
                warnings,
                ["windows checks have been unverified since aaaa000: owed by owed (23 hours)"]
            );
        }
    }
}

#[test]
fn an_overdue_family_yields_to_a_newer_tip_after_its_slice_cap() {
    let (world, ctx, tip, within, owed, rest, owed_since) = overdue_batch_world();
    let master = world.master();
    let newer = commit("cccc000");

    let git = world.git.clone();
    let moved = tip.clone();
    let next_tip = newer.clone();
    world.work.before_batches.lock().unwrap().insert(
        "owed".to_owned(),
        Arc::new(move || {
            if git.tip("master").unwrap() == moved {
                git.set_tip("staging", next_tip.clone());
            }
        }),
    );
    let clock = world.clock.clone();
    world.work.on_family_run.lock().unwrap().insert(
        (tip.clone(), "owed".to_owned()),
        Arc::new(move || {
            clock.advance(OWED_SLICE_S);
        }),
    );

    world
        .verifier()
        .with_host("windows")
        .verify(&ctx, &tip)
        .unwrap();

    assert_eq!(world.master(), tip);
    let first_batch: Vec<String> = owed[..UNMEASURED_BATCH]
        .iter()
        .map(|c| c.check.to_string())
        .collect();
    assert_eq!(
        ran_with_master(&world),
        vec![
            (vec![within.check.to_string()], master),
            (first_batch, tip.clone()),
        ],
        "first overdue batch runs, then round yields before second batch and rest"
    );
    let gap = world.hub.tip_coverage().unwrap().platforms[&Os::Windows]
        .deferred
        .clone()
        .expect("overdue family remains deferred until all batches pass");
    assert_eq!(gap.families, ["other".to_owned(), "owed".to_owned()].into());
    assert_eq!(gap.owed_since.get("owed"), Some(&owed_since));

    // On the newer tip, the first batch's results are cached by content hash, so the second
    // batch finishes the overdue family and clears the gap.
    world.work.before_batches.lock().unwrap().clear();
    world.work.add_landing("tk.34", &["cccc000"], &["src/b"]);
    world.land(&newer);
    let mut within_next = within.clone();
    within_next.key.hash = InputHash::new("d".repeat(64)).unwrap();
    let mut all_next = vec![within_next.clone()];
    all_next.extend(owed.iter().cloned());
    all_next.push(rest);
    world.work.set_checks(&newer, all_next);

    world
        .verifier()
        .with_host("windows")
        .verify(&ctx, &newer)
        .unwrap();

    assert_eq!(world.master(), newer);
    assert!(
        world.hub.tip_coverage().unwrap().platforms[&Os::Windows]
            .deferred
            .is_none(),
        "second round finishes the remaining overdue batch and clears the gap"
    );
}

#[test]
fn an_overdue_family_keeps_running_past_its_slice_cap_without_a_newer_tip() {
    let (world, ctx, tip, within, owed, rest, _) = overdue_batch_world();
    let master = world.master();

    let clock = world.clock.clone();
    world.work.on_family_run.lock().unwrap().insert(
        (tip.clone(), "owed".to_owned()),
        Arc::new(move || {
            clock.advance(OWED_SLICE_S);
        }),
    );

    world
        .verifier()
        .with_host("windows")
        .verify(&ctx, &tip)
        .unwrap();

    assert_eq!(world.master(), tip);
    let first_batch: Vec<String> = owed[..UNMEASURED_BATCH]
        .iter()
        .map(|c| c.check.to_string())
        .collect();
    let second_batch: Vec<String> = owed[UNMEASURED_BATCH..]
        .iter()
        .map(|c| c.check.to_string())
        .collect();
    assert_eq!(
        ran_with_master(&world),
        vec![
            (vec![within.check.to_string()], master),
            (first_batch, tip.clone()),
            (second_batch, tip.clone()),
            (vec![rest.check.to_string()], tip),
        ]
    );
    assert!(
        world.hub.tip_coverage().unwrap().platforms[&Os::Windows]
            .deferred
            .is_none()
    );
}

#[test]
fn an_overdue_family_runs_one_slice_even_when_build_exceeds_cap() {
    let (world, ctx, tip, within, owed, _, _) = overdue_batch_world();
    let master = world.master();

    let git = world.git.clone();
    let clock = world.clock.clone();
    let moved = tip.clone();
    world.work.before_batches.lock().unwrap().insert(
        "owed".to_owned(),
        Arc::new(move || {
            if git.tip("master").unwrap() == moved {
                git.set_tip("staging", commit("cccc000"));
                clock.advance(OWED_SLICE_S + 60.0);
            }
        }),
    );

    world
        .verifier()
        .with_host("windows")
        .verify(&ctx, &tip)
        .unwrap();

    assert_eq!(world.master(), tip);
    let first_batch: Vec<String> = owed[..UNMEASURED_BATCH]
        .iter()
        .map(|c| c.check.to_string())
        .collect();
    assert_eq!(
        ran_with_master(&world),
        vec![(vec![within.check.to_string()], master), (first_batch, tip),],
        "at least one overdue batch still runs even when the build exceeded the slice cap"
    );
}

/// Four tips on `Os::Windows`, each with one check within the budget and the `size` checks of
/// an overdue family past it, every one with new inputs at each tip. Once `master` reaches a
/// tip, the next tip lands while the family's first batch runs.
fn swept_world(size: usize) -> (World, Context, Vec<Commit>) {
    let world = World::new();
    let master = world.master();
    let mut ctx = world.ctx("m-2");
    ctx.config.tip.seconds = 150.0 / DEFAULT_TIP_RATE;
    let tips: Vec<Commit> = ["bbbb000", "cccc000", "dddd000", "eeee000"]
        .into_iter()
        .map(commit)
        .collect();
    let at_tip = |round: usize| -> Vec<TipCheck> {
        let mut within = windows_check("unit", "a", 'a');
        within.key.hash = InputHash::new(format!("{round:x}").repeat(64)).unwrap();
        let owed = (0..size).map(|i| {
            let mut check = windows_check("owed", &format!("c{i:03}"), 'b');
            check.key.hash = InputHash::new(format!("{round:x}{i:063x}")).unwrap();
            check
        });
        std::iter::once(within).chain(owed).collect()
    };
    let mut scoring = vec![scored("unit:a", 9)];
    scoring.extend((0..size).map(|i| scored(&format!("owed:c{i:03}"), 0)));
    *world.work.scoring.lock().unwrap() = Some(Scoring {
        areas: vec!["src".to_owned()],
        checks: scoring,
    });
    for (round, tip) in tips.iter().enumerate() {
        world
            .work
            .add_landing(&format!("tk.{}", 40 + round), &[tip.as_str()], &["src/b"]);
        world.work.set_checks(tip, at_tip(round + 1));
    }
    let owed_since = world.clock.now();
    world.hub.set_tip_coverage(TipCoverage {
        platforms: [(
            Os::Windows,
            PlatformVerification {
                through: master.clone(),
                deferred: Some(DeferredPlatform {
                    since: master.clone(),
                    last_good: master,
                    families: ["owed".to_owned()].into(),
                    owed_since: [("owed".to_owned(), owed_since)].into(),
                    swept: std::collections::BTreeMap::new(),
                }),
            },
        )]
        .into(),
        ..TipCoverage::default()
    });
    world.clock.advance(25.0 * 3600.0);
    // Once `master` reaches a tip, the next tip lands while its first overdue batch runs.
    let git = world.git.clone();
    let following = tips.clone();
    world.work.before_batches.lock().unwrap().insert(
        "owed".to_owned(),
        Arc::new(move || {
            let master = git.tip("master").unwrap();
            if let Some(at) = following.iter().position(|tip| *tip == master) {
                git.set_tip("staging", following[at + 1].clone());
            }
        }),
    );

    (world, ctx, tips)
}

/// A family too large to finish between two tips is swept across rounds. Each tip changes the
/// inputs of every check of the family, as a client build does for each interface replay, so
/// no result carries over by content hash, and every round has time for one batch before a
/// newer tip ends it. The family's checks that passed at earlier tips of the sweep are not run
/// again, each round starts where the last one stopped, and the family is no longer owed once
/// every check has passed. Before the sweep, the gap cleared only when every check of the
/// family passed at one tip: from 2026-12-07 to 2026-12-10 jarvis and multivac owed the
/// macOS `client-interface` family, about 163,000 checks, for three days.
#[test]
fn an_overdue_family_too_large_for_one_tip_is_swept_across_tips() {
    let size = 3 * UNMEASURED_BATCH;
    let (world, ctx, tips) = swept_world(size);
    // Each round runs the checks after the last one before it, at least one batch of them,
    // until the sweep has covered all of them.
    let mut next = 0;
    for (round, tip) in tips[..3].iter().enumerate() {
        world.land(tip);
        let clock = world.clock.clone();
        world.work.on_family_run.lock().unwrap().insert(
            (tip.clone(), "owed".to_owned()),
            Arc::new(move || clock.advance(OWED_SLICE_S)),
        );
        world.work.masters.lock().unwrap().clear();
        world
            .verifier()
            .with_host("windows")
            .verify(&ctx, tip)
            .unwrap();

        assert_eq!(world.master(), *tip);
        let ran: Vec<String> = ran_with_master(&world)
            .into_iter()
            .filter(|(_, at)| at == tip)
            .flat_map(|(names, _)| names)
            .collect();
        let expected: Vec<String> = (next..next + ran.len())
            .map(|i| format!("owed:c{i:03}"))
            .collect();
        assert!(!ran.is_empty(), "round {round} runs a batch of the sweep");
        assert_eq!(
            ran, expected,
            "round {round} starts where the sweep stopped"
        );
        next += ran.len();
        if next == size {
            break;
        }
    }
    assert_eq!(next, size, "three rounds cover every check of the family");
    let gap = world.hub.tip_coverage().unwrap().platforms[&Os::Windows]
        .deferred
        .clone();
    assert!(
        gap.as_ref()
            .is_none_or(|gap| !gap.families.contains("owed")),
        "the sweep covered every check of the family: {gap:?}"
    );
}
