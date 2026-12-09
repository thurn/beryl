//! The gate's plan for a change of thousands of files. The gate once tested every listed check
//! and every family's patterns against the whole list of changed paths, one path at a time, so
//! its planning grew with the number of checks times the number of changed files. These tests
//! count the path matches a plan makes, never the time it takes.

use super::*;

/// The changed files: `count` files in 100 directories under `src`, the second half deleted.
fn changed_files(count: usize) -> (Vec<String>, Vec<String>) {
    let paths: Vec<String> = (0..count)
        .map(|i| format!("src/m{}/g{i}.rs", i % 100))
        .collect();
    let deleted = paths[count / 2..].to_vec();
    (paths, deleted)
}

/// Plans a change of `files` files against a manifest with one regression family of `checks`
/// listed checks, each naming two files of its own, and `families` other families that the
/// change does not touch. Returns the plan's text and the number of path matches made.
fn plan_large_change(files: usize, checks: usize, families: usize) -> (String, u64) {
    let mut manifest = String::from(
        "[family.unit]\nkind = \"regression\"\nadapter = \"jsonl\"\nplatforms = \"any\"\n\
         list = \"lister\"\nrun = \"runner {checks}\"\ninputs = [\"src/**\"]\n\
         own_inputs_run_in_gate = true\n\
         gate_inputs = { \"unit:c1\" = [\"other/**\", \"src/*/never.rs\"] }\n\
         always_when = [\"lib/*.toml\"]\n",
    );
    for i in 0..families {
        let _ = write!(
            manifest,
            "\n[family.n{i}]\nkind = \"regression\"\nadapter = \"nextest\"\n\
             platforms = [\"macos\"]\ninputs = [\"area{i}/**\", \"area{i}/*/x{i}.rs\"]\n"
        );
    }
    let (paths, deleted) = changed_files(files);
    let world = world(&manifest, &[], FakeHistory::default());
    world
        .git
        .set_object("src", Oid::new("a".repeat(40)).unwrap());
    let listing: Vec<String> = (0..checks)
        .map(|i| {
            format!(
                "{{\"check\": \"unit:c{i}\", \"inputs\": [\"src/m{}/g{i}.rs\", \"src/m{}/g{}.rs\"]}}",
                i % 100,
                (i + 1) % 100,
                i + 1
            )
        })
        .collect();
    *world.launcher.listing.lock().unwrap() = listing.join("\n");
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut trees = FakeTrees::new(&world.dir, &refs);
    trees.deleted = deleted.clone();
    trees.tracked = paths[..files / 2].to_vec();
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        trees,
    );
    let verb = CheckVerb {
        checks,
        express: None,
    };
    let before = ignite_core::inputs::matches_tried();
    let reply = verb.run(
        &world.ctx,
        &Request {
            verb: "check".to_owned(),
            args: vec!["--plan".to_owned()],
            cwd: world.dir.clone(),
            session: None,
            wait_s: 1,
            pid: None,
        },
    );
    let tried = ignite_core::inputs::matches_tried() - before;
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    (reply.text, tried)
}

/// A change of 5,000 files against a family of 2,000 listed checks and 300 untouched families.
/// Matching path by path made 6.75 million matches. With the changed paths indexed once, each
/// pattern costs a lookup, so the plan makes about 11,000.
#[test]
fn a_change_of_thousands_of_files_is_planned_without_matching_every_path() {
    let (text, tried) = plan_large_change(5_000, 2_000, 300);
    assert!(text.contains("checks"), "{text}");
    assert!(tried < 50_000, "{tried} path matches");
}

/// Each listed check adds a few matches, however many files the change holds. A family may
/// still test each changed path once, such as against its `always_when` patterns, but no
/// listed check does.
#[test]
fn a_listed_check_costs_the_same_for_a_change_of_any_size() {
    let per_check = |files: usize| {
        let (_, fewer) = plan_large_change(files, 500, 10);
        let (_, more) = plan_large_change(files, 1_500, 10);
        (more - fewer) / 1_000
    };
    let (small, large) = (per_check(500), per_check(5_000));
    assert!(large <= 10, "{large} matches per check for 5,000 files");
    assert_eq!(
        small, large,
        "matches per check for 500 files and for 5,000"
    );
}
