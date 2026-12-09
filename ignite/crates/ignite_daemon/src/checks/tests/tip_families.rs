//! A machine's `tip_families`: the families it lists, builds and runs in tip rounds. A family
//! left out is keyed from the listing another machine kept at the hub, and nothing is built
//! for it here.

use super::*;

use crate::tip::ListingPhase;

fn tree() -> TreeId {
    TreeId::new("tree-01").unwrap()
}

/// The `lister <family>` commands that listed `family`.
fn lists(world: &World, family: &str) -> Vec<Vec<String>> {
    world
        .launcher
        .commands("lister")
        .into_iter()
        .filter(|args| args.get(1).is_some_and(|f| f == family))
        .collect()
}

/// A slow Windows machine that verified every family in tip rounds built the products of
/// portable families whose checks the Macs had already claimed. With `tip_families` naming
/// only its Windows family, it lists and builds nothing for `rust`, and still keys `rust`'s
/// checks from the Mac's kept listing so that the round knows what must pass.
#[test]
fn a_family_left_out_of_tip_families_is_never_listed_or_built_in_a_tip_round() {
    let manifest = r#"
[product.binary]
build = "builder"
inputs = ["src"]
outputs = ["out"]

[family.rust]
kind = "regression"
adapter = "jsonl"
platforms = "any"
needs = ["binary"]
builds = true
list = "lister rust"
run = "runner {checks}"
inputs = ["src"]

[family.win]
kind = "regression"
adapter = "jsonl"
platforms = ["windows"]
list = "lister win"
run = "runner {checks}"
inputs = ["src"]
"#;
    let world = world(manifest, &[], FakeHistory::default());
    *world.launcher.listing.lock().unwrap() =
        "{\"check\": \"rust:a\"}\n{\"check\": \"win:w\"}\n".to_owned();
    let mut windows = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        FakeTrees::new(&world.dir, &[]),
    );
    let settings = &mut Arc::get_mut(&mut windows).unwrap().settings;
    settings.os = Os::Windows;
    settings.tip_families = Some(vec!["win".to_owned()]);

    // Before any machine has listed `rust`, the round waits for its listing.
    let cold = windows.regression_checks(&world.ctx, &tree()).unwrap();
    assert!(world.builds.requests().is_empty(), "nothing was built");
    assert!(lists(&world, "rust").is_empty());
    assert_eq!(lists(&world, "win").len(), 1);
    let checks: Vec<(&str, bool)> = cold
        .checks
        .iter()
        .map(|c| (c.check.as_str(), c.runnable))
        .collect();
    assert_eq!(checks, [("win:w", true)]);
    assert_eq!(cold.unlisted.len(), 1, "{:?}", cold.unlisted);
    assert_eq!(
        cold.unlisted[0].name,
        CheckName::new("rust:listing").unwrap()
    );
    assert!(!cold.unlisted[0].reportable);

    // The Mac lists `rust`, building its product, and keeps the listing at the hub.
    let mac = world.checks.regression_checks(&world.ctx, &tree()).unwrap();
    let mac_rust = mac.checks.iter().find(|c| c.family == "rust").unwrap();
    let builds = world.builds.requests().len();
    assert!(builds > 0);
    let rust_lists = lists(&world, "rust").len();

    let build_phase = windows
        .regression_checks_for(
            &world.ctx,
            &tree(),
            ListingPhase::Build,
            ignite_core::protocol::Class::Tip,
        )
        .unwrap();
    assert!(build_phase.checks.is_empty(), "{:?}", build_phase.checks);
    assert!(
        build_phase.unlisted.is_empty(),
        "{:?}",
        build_phase.unlisted
    );
    let warm = windows.regression_checks(&world.ctx, &tree()).unwrap();
    assert!(warm.unlisted.is_empty(), "{:?}", warm.unlisted);
    let rust = warm.checks.iter().find(|c| c.family == "rust").unwrap();
    assert_eq!(rust.key, mac_rust.key);
    assert!(!rust.runnable);
    assert_eq!(
        world.builds.requests().len(),
        builds,
        "Windows built nothing"
    );
    assert_eq!(lists(&world, "rust").len(), rust_lists);
}

/// Tip verification lists every family again on each round while a commit waits. A
/// machine-relative family (the frame counts) was listed afresh on each one to observe the
/// machine's calibration, and its listing needs the client build: in a landing tree that idle
/// work had moved to another commit in between, each round rebuilt the client, eight times for
/// one commit. The listing this daemon made at the commit is used again instead, so neither
/// family that needs the product asks for it on the second round, and new inputs list it again.
#[test]
fn a_machine_relative_family_is_listed_and_built_once_per_commit_in_tip_rounds() {
    let manifest = r#"
[product.binary]
build = "builder"
inputs = ["src"]
outputs = ["out"]

[family.meter]
kind = "regression"
adapter = "jsonl"
platforms = ["macos"]
machine_relative = true
needs = ["binary"]
list = "lister meter"
run = "runner {checks}"
inputs = ["src"]

[family.frames]
kind = "regression"
adapter = "jsonl"
platforms = ["macos"]
needs = ["binary"]
list = "lister frames"
run = "runner {checks}"
inputs = ["src"]
"#;
    let world = world(manifest, &[], FakeHistory::default());
    *world.launcher.listing.lock().unwrap() =
        "{\"check\": \"meter:a\", \"digest\": \"calibration-1\"}\n{\"check\": \"frames:a\"}\n"
            .to_owned();
    let round = || world.checks.regression_checks(&world.ctx, &tree()).unwrap();

    let first = round();
    assert!(first.unlisted.is_empty(), "{:?}", first.unlisted);
    assert_eq!(first.checks.len(), 2);
    assert_eq!(lists(&world, "meter").len(), 1);
    let builds = world.builds.requests().len();
    assert!(builds > 0);

    let second = round();
    assert_eq!(second.checks, first.checks);
    assert_eq!(lists(&world, "meter").len(), 1, "listed once at the commit");
    assert_eq!(lists(&world, "frames").len(), 1);
    assert_eq!(world.builds.requests().len(), builds, "nothing was built");

    // New inputs, as at the next commit, list the family again and observe the calibration.
    world
        .git
        .set_object("src", ignite_core::ids::Oid::new("b".repeat(40)).unwrap());
    *world.launcher.listing.lock().unwrap() =
        "{\"check\": \"meter:a\", \"digest\": \"calibration-2\"}\n{\"check\": \"frames:a\"}\n"
            .to_owned();
    let next = round();
    assert_eq!(lists(&world, "meter").len(), 2);
    assert!(world.builds.requests().len() > builds);
    let key = |set: &crate::tip::TipSet| {
        set.checks
            .iter()
            .find(|c| c.family == "meter")
            .unwrap()
            .key
            .clone()
    };
    assert_ne!(key(&next), key(&first));
}
