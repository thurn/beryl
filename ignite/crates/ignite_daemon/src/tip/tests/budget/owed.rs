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
        vec![
            (vec![within.check.to_string()], master),
            (first_batch, tip),
        ],
        "at least one overdue batch still runs even when the build exceeded the slice cap"
    );
}
