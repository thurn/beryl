//! Observed reads: a Rust test's hash covers the files its build was observed to read and the
//! files it opened at run time, with no manifest entry naming them, and no file it did not read.

use super::*;

/// A Rust test family whose product names a data file the tests never read, so that it rebuilds
/// when that file changes.
const REPOSITORY: &str = r#"
[product.rust-tests]
build = "cargo build --tests"
dir = "rust"
inputs = ["crate-closure", "rust/Cargo.toml", "data/built-from.json"]
outputs = ["rust/target"]

[family.rust]
kind = "regression"
adapter = "nextest"
platforms = ["macos"]
needs = ["rust-tests"]
inputs = ["crate-closure", "rust/Cargo.toml"]
"#;

const TRACKED: &[&str] = &[
    "data/built-from.json",
    "data/opened.json",
    "data/included.tsv",
    "data/unread.json",
    "data/watched.json",
    "rust/Cargo.lock",
    "rust/Cargo.toml",
    "rust/crates/core/src/lib.rs",
];

const METADATA: &str = r#"{"packages": [{"name": "core",
    "manifest_path": "/repo/rust/crates/core/Cargo.toml", "dependencies": []}],
    "workspace_root": "/repo/rust"}"#;

fn oid(c: char) -> Oid {
    Oid::new(c.to_string().repeat(40)).unwrap()
}

/// The world of [`REPOSITORY`], whose tree's target directory holds the dep-info of `core`'s
/// test binary, which includes `data/included.tsv`.
fn repository() -> World {
    let world = world(REPOSITORY, &[], FakeHistory::default());
    for path in TRACKED.iter().copied().chain(["rust/crates/core"]) {
        world.git.set_object(path, oid('a'));
    }
    *world.launcher.listing.lock().unwrap() = NEXTEST_LISTING.to_owned();
    let deps = world.dir.join("rust/target/debug/deps");
    fs::create_dir_all(&deps).unwrap();
    let root = world.dir.display();
    fs::write(
        deps.join("core-1a2b.d"),
        format!(
            "{root}/rust/target/debug/deps/core-1a2b: {root}/rust/crates/core/src/lib.rs \
             {root}/rust/crates/core/src/../../../../data/included.tsv\n"
        ),
    )
    .unwrap();
    world
}

fn tree_with(world: &World, changed: &[&str]) -> FakeTrees {
    let mut trees = FakeTrees::new(&world.dir, changed);
    trees.tracked = TRACKED.iter().map(|s| (*s).to_owned()).collect();
    trees.graph.add_workspace(METADATA, "/repo").unwrap();
    trees
}

/// The key of the family's one test on `checks`, and what its hash covers.
fn keyed(world: &World, checks: &Checks) -> Keyed {
    let tree = checks
        .open(&world.ctx, &TreeId::new("tree-01").unwrap())
        .unwrap()
        .1;
    let mut probe = CheckRun::default();
    let prepared = checks.prepare(&world.ctx, &tree, &["rust"], &options(false), &mut probe);
    assert_eq!(prepared.len(), 1, "{probe:?}");
    prepared[0].keyed[0].clone()
}

fn listings_made(world: &World) -> usize {
    world
        .launcher
        .commands("cargo")
        .iter()
        .filter(|args| args[2] == "list")
        .count()
}

#[test]
fn an_included_file_enters_the_hash_and_an_unread_one_does_not() {
    let world = repository();
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    let before = keyed(&world, &checks);
    let paths: Vec<&str> = before.inputs.iter().map(|(p, _)| p.as_str()).collect();
    assert!(paths.contains(&"data/included.tsv"), "{paths:?}");
    // The product's own path input decides when it rebuilds, not what a test read.
    assert!(!paths.contains(&"data/built-from.json"), "{paths:?}");

    world.git.set_object("data/unread.json", oid('b'));
    assert_eq!(keyed(&world, &checks).key, before.key);
    assert_eq!(listings_made(&world), 1, "the kept listing still holds");
    // The listing is made again, since the product's inputs enter the listing hash, but the
    // test's own hash stays.
    world.git.set_object("data/built-from.json", oid('b'));
    assert_eq!(keyed(&world, &checks).key, before.key);
    let listed = listings_made(&world);

    world.git.set_object("data/included.tsv", oid('b'));
    let after = keyed(&world, &checks);
    assert_ne!(after.key, before.key);
    assert_eq!(
        listings_made(&world),
        listed + 1,
        "a listing whose observed files changed is made again"
    );
}

/// A family can leave a data file out of its declared inputs because a package's test still
/// hashes what the packages it depends on were observed to read. Here `app` depends on `core`,
/// whose build embeds `data/included.tsv`: `app`'s test is keyed over that file, though no unit
/// of `app` names it, and over no file that neither package reads.
#[test]
fn a_test_hashes_what_the_packages_it_depends_on_embed() {
    let world = repository();
    world.git.set_object("rust/crates/app", oid('a'));
    *world.launcher.listing.lock().unwrap() = NEXTEST_LISTING.replace(
        "}}}}}}",
        "}}}}, \"app\": {\"binary-id\": \"app\", \"binary-name\": \"app\", \
         \"package-name\": \"app\", \"testcases\": {\"b\": {\"ignored\": false, \
         \"filter-match\": {\"status\": \"matches\"}}}}}}",
    );
    let mut trees = FakeTrees::new(&world.dir, &[]);
    trees.tracked = TRACKED.iter().map(|s| (*s).to_owned()).collect();
    trees
        .graph
        .add_workspace(
            r#"{"packages": [{"name": "core",
                "manifest_path": "/repo/rust/crates/core/Cargo.toml", "dependencies": []},
                {"name": "app", "manifest_path": "/repo/rust/crates/app/Cargo.toml",
                "dependencies": [{"name": "core", "kind": null,
                "path": "/repo/rust/crates/core"}]}],
                "workspace_root": "/repo/rust"}"#,
            "/repo",
        )
        .unwrap();
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        trees,
    );
    let app = || {
        let tree = checks
            .open(&world.ctx, &TreeId::new("tree-01").unwrap())
            .unwrap()
            .1;
        let mut probe = CheckRun::default();
        let prepared = checks.prepare(&world.ctx, &tree, &["rust"], &options(false), &mut probe);
        prepared[0]
            .keyed
            .iter()
            .find(|keyed| keyed.listed.check == name("rust:app::b"))
            .unwrap_or_else(|| panic!("{probe:?}"))
            .clone()
    };
    let before = app();
    let paths: Vec<&str> = before.inputs.iter().map(|(p, _)| p.as_str()).collect();
    assert!(paths.contains(&"data/included.tsv"), "{paths:?}");

    world.git.set_object("data/unread.json", oid('b'));
    assert_eq!(app().key, before.key);
    world.git.set_object("data/included.tsv", oid('b'));
    assert_ne!(app().key, before.key);
}

/// The world of [`repository`], whose target directory also holds two runs of `core`'s build
/// script: `core-0c0c` watches `data/watched.json`, and `core-0dea`, which a build of another
/// commit left behind, watches `..`, the directory `rust/crates`.
fn scripted() -> World {
    let world = repository();
    world.git.set_object("rust/crates", oid('a'));
    let build = world.dir.join("rust/target/debug/build");
    for (dir, watched) in [
        ("core-0c0c", "../../../data/watched.json"),
        ("core-0dea", ".."),
    ] {
        fs::create_dir_all(build.join(dir)).unwrap();
        fs::write(
            build.join(dir).join("output"),
            format!("cargo:rerun-if-changed={watched}\n"),
        )
        .unwrap();
    }
    world
}

fn read_paths(world: &World) -> Vec<String> {
    let checks = daemon(
        world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(world, &[]),
    );
    let mut paths: Vec<String> = keyed(world, &checks)
        .inputs
        .iter()
        .map(|(p, _)| p.clone())
        .collect();
    paths.retain(|p| p.starts_with("data/") || p.starts_with("rust/crates"));
    paths
}

#[test]
fn a_build_script_output_the_build_did_not_use_adds_no_path() {
    let world = scripted();
    // The list command forwards Cargo's messages, which name the run directory the build used.
    let out_dir = world.dir.join("rust/target/debug/build/core-0c0c/out");
    let messages = format!(
        "{}\n{}\n",
        serde_json::json!({"reason": "build-script-executed", "package_id": "core",
            "out_dir": out_dir.to_str().unwrap()}),
        serde_json::json!({"reason": "build-finished", "success": true}),
    );
    *world.launcher.listing.lock().unwrap() = format!("{messages}{NEXTEST_LISTING}");
    assert_eq!(
        read_paths(&world),
        ["data/included.tsv", "data/watched.json", "rust/crates/core"]
    );
}

#[test]
fn without_cargos_messages_every_build_script_output_is_read() {
    let world = scripted();
    let paths = read_paths(&world);
    assert!(paths.contains(&"data/watched.json".to_owned()), "{paths:?}");
    assert!(paths.contains(&"rust/crates".to_owned()), "{paths:?}");
}

#[test]
fn a_kept_listing_brings_its_observed_reads_to_another_machine() {
    let world = repository();
    let first = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    let made = keyed(&world, &first);
    // Another machine whose target directory holds nothing finds the listing at the hub.
    fs::remove_dir_all(world.dir.join("rust/target")).unwrap();
    let other = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    assert_eq!(keyed(&world, &other).key, made.key);
    assert_eq!(listings_made(&world), 1);
}

#[test]
fn a_change_to_an_included_file_keeps_the_family_in_scope() {
    let world = repository();
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    keyed(&world, &checks);
    let families = [("rust", &checks.settings.manifest.families["rust"].family)];
    for (changed, in_scope) in [("data/included.tsv", true), ("data/unread.json", false)] {
        let tree = checks
            .open(&world.ctx, &TreeId::new("tree-01").unwrap())
            .unwrap()
            .1;
        let (affected, _) = checks.scope(&world.ctx, &tree, &families, &[changed.to_owned()]);
        assert_eq!(!affected.is_empty(), in_scope, "{changed}");
    }
}

/// The world of [`repository`], whose test `rust:core::a` passes and opens `data/opened.json`
/// at run time through the helper.
fn opening() -> World {
    let world = repository();
    *world.launcher.nextest_run.lock().unwrap() =
        "{\"type\":\"test\",\"event\":\"ok\",\"name\":\"core::core$a\"}\n".to_owned();
    *world.launcher.nextest_reads.lock().unwrap() = "core\ta\tdata/opened.json\n".to_owned();
    world
}

fn test_runs(world: &World) -> usize {
    world.launcher.commands("cargo").len() - listings_made(world)
}

fn run_on(world: &World, checks: &Checks) -> CheckRun {
    let tree = TreeId::new("tree-01").unwrap();
    checks.run(&world.ctx, &tree, &[name("rust:core::a")], &options(false))
}

#[test]
fn a_file_a_test_opened_enters_its_hash_and_an_unopened_one_does_not() {
    let world = opening();
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    let unknown = keyed(&world, &checks);
    assert!(
        !unknown.reads.may_hit(),
        "no list is kept before the first run"
    );
    assert!(run_on(&world, &checks).passed());
    assert_eq!(test_runs(&world), 1);

    let known = keyed(&world, &checks);
    let paths: Vec<&str> = known.inputs.iter().map(|(p, _)| p.as_str()).collect();
    assert!(paths.contains(&"data/opened.json"), "{paths:?}");
    // The run stored its result under the hash its list gives, so the next run is answered
    // from the cache.
    assert!(run_on(&world, &checks).passed());
    assert_eq!(test_runs(&world), 1);

    world.git.set_object("data/unread.json", oid('b'));
    assert_eq!(keyed(&world, &checks).key, known.key);
    world.git.set_object("data/opened.json", oid('b'));
    assert_ne!(keyed(&world, &checks).key, known.key);
}

#[test]
fn a_list_that_changes_replaces_the_old_one() {
    let world = opening();
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    assert!(run_on(&world, &checks).passed());
    // The opened file now names another file to open, so the test runs on its new inputs and
    // records both.
    world.git.set_object("data/opened.json", oid('b'));
    *world.launcher.nextest_reads.lock().unwrap() =
        "core\ta\tdata/opened.json\ncore\ta\tdata/unread.json\n".to_owned();
    assert!(run_on(&world, &checks).passed());
    assert_eq!(test_runs(&world), 2);
    let paths: Vec<String> = keyed(&world, &checks)
        .inputs
        .iter()
        .map(|(p, _)| p.clone())
        .collect();
    assert!(paths.contains(&"data/unread.json".to_owned()), "{paths:?}");
    assert!(run_on(&world, &checks).passed());
    assert_eq!(test_runs(&world), 2, "the new list's hash holds the result");
}

#[test]
fn a_kept_read_list_serves_another_machine() {
    let world = opening();
    let first = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    assert!(run_on(&world, &first).passed());
    let other = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    assert!(keyed(&world, &other).reads.may_hit());
    assert!(run_on(&world, &other).passed());
    assert_eq!(test_runs(&world), 1);
}

#[test]
fn a_change_to_an_opened_file_keeps_the_family_in_scope() {
    let world = opening();
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    assert!(run_on(&world, &checks).passed());
    let families = [("rust", &checks.settings.manifest.families["rust"].family)];
    let tree = checks
        .open(&world.ctx, &TreeId::new("tree-01").unwrap())
        .unwrap()
        .1;
    for (changed, in_scope) in [("data/opened.json", true), ("data/unread.json", false)] {
        let (affected, _) = checks.scope(&world.ctx, &tree, &families, &[changed.to_owned()]);
        assert_eq!(!affected.is_empty(), in_scope, "{changed}");
    }
}

#[test]
fn a_recorded_runtime_deletion_forces_the_check_and_an_unread_deletion_is_out_of_scope() {
    let mut world = opening();
    world.ctx.config.gate.seconds = 0.01;
    let first = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    assert!(run_on(&world, &first).passed());
    let tree = TreeId::new("tree-01").unwrap();

    let gate_deletion = |path: &str| {
        let mut trees = tree_with(&world, &[path]);
        trees.deleted = trees.changed.clone();
        trees.tracked.retain(|tracked| tracked != path);
        let checks = daemon(
            &world,
            ignite_store::local::open_in_memory().unwrap(),
            trees,
        );
        checks.gate(&world.ctx, &tree, &options(false))
    };

    let unread = gate_deletion("data/unread.json");
    assert!(unread.run.passed(), "{unread:?}");
    assert_eq!(unread.run.out_of_scope, ["rust"]);
    assert_eq!(unread.run.ran, 0);

    // A product input changed the listing hash, but the package's recorded test reads
    // are still available under its unchanged coarse hash.
    world.git.set_object("data/built-from.json", oid('b'));
    world.builds.never_built(&tree, "rust-tests");
    *world.launcher.nextest_run.lock().unwrap() =
        "{\"type\":\"test\",\"event\":\"failed\",\"name\":\"core::core$a\",\
         \"stdout\":\"data/opened.json: file not found\"}\n"
            .to_owned();
    let opened = gate_deletion("data/opened.json");
    assert_eq!(opened.scoped, ["rust"]);
    assert_eq!(opened.budget.unwrap().forced.0, 1);
    assert!(opened.run.cold_families.is_empty());
    assert_eq!(outcome(&opened.run, "rust:core::a"), Outcome::Fail);
    let output = opened.run.failures[0].output.as_ref().unwrap();
    assert!(
        fs::read_to_string(output)
            .unwrap()
            .contains("data/opened.json")
    );
}

#[test]
fn keying_shares_inputs_across_checks_and_tip_records() {
    use crate::checks::listings::{Listing, Origin};

    let world = opening();
    let cases = (0..128)
        .map(|i| {
            format!(
                r#""test_{i:03}": {{"ignored": false, "filter-match": {{"status": "matches"}}}}"#
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    *world.launcher.listing.lock().unwrap() =
        NEXTEST_LISTING.replace(r#""testcases": {"#, &format!(r#""testcases": {{{cases}, "#));
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    let before = keyed(&world, &checks);
    assert!(run_on(&world, &checks).passed());
    let tree_id = TreeId::new("tree-01").unwrap();
    let (_, tree) = checks.open(&world.ctx, &tree_id).unwrap();
    let family = &checks.settings.manifest.families["rust"].family;
    let mut probe = CheckRun::default();
    let prepared = checks.prepare(&world.ctx, &tree, &["rust"], &options(false), &mut probe);
    let records = &prepared[0].keyed;
    assert_eq!(records.len(), 129, "{probe:?}");
    let plain = &records[1];
    assert_eq!(plain.key.hash, before.key.hash);
    for record in &records[1..] {
        assert!(Arc::ptr_eq(&plain.inputs, &record.inputs));
        assert!(Arc::ptr_eq(&record.inputs, &record.clone().inputs));
    }
    let recorded = &records[0];
    let with_path = |path: &str| {
        let mut expected = before.inputs.to_vec();
        expected.push((path.to_owned(), oid('a')));
        expected.sort();
        expected
    };
    let opened = with_path("data/opened.json");
    assert_eq!(recorded.inputs.as_ref(), opened);
    assert_eq!(recorded.key.hash, checks.hash(family, &opened, None));

    let tip = checks.regression_checks(&world.ctx, &tree_id).unwrap();
    assert_eq!(tip.checks.len(), records.len());
    for (check, record) in tip.checks.iter().zip(records) {
        assert_eq!(check.key, record.key);
        let paths: Vec<_> = record.inputs.iter().map(|(path, _)| path).collect();
        assert!(check.inputs.iter().eq(paths));
    }
    assert!(Arc::ptr_eq(&tip.checks[1].inputs, &tip.checks[2].inputs));
    assert!(Arc::ptr_eq(
        &tip.checks[1].inputs,
        &tip.checks[1].clone().inputs
    ));

    world.git.set_object("data", oid('a'));
    let declared = |test, path: &str| Listed {
        check: name(test),
        inputs: vec![path.to_owned()],
        ..plain.listed.clone()
    };
    let listing = Listing {
        checks: vec![
            recorded.listed.clone(),
            declared("rust:core::declared_opened", "data/opened.json"),
            declared("rust:core::declared_unread", "data/unread.json"),
        ],
        origin: Origin::Scoped,
        reads: Some(BTreeMap::from([(
            "core".to_owned(),
            vec!["data/included.tsv".to_owned()],
        )])),
    };
    let (records, broken, _) =
        checks.key_listing(&world.ctx, &tree, ("rust", family), &listing, None);
    assert!(broken.is_empty(), "{broken:?}");
    assert_eq!(records[0].key, recorded.key);
    assert_eq!(records[1].key.hash, recorded.key.hash);
    assert!(Arc::ptr_eq(&records[0].inputs, &records[1].inputs));
    let unread = with_path("data/unread.json");
    assert_eq!(records[2].inputs.as_ref(), unread);
    assert_eq!(records[2].key.hash, checks.hash(family, &unread, None));
    assert_ne!(records[2].key.hash, recorded.key.hash);
}

/// A gate runs its families on threads of one view, so another family can store its results
/// between this family's run and its own storing. The check must still get the key a lone run
/// gives it: the same inputs give the same key, and the next run is answered from the cache.
#[test]
fn another_family_settling_first_keeps_this_familys_read_list() {
    let world = opening();
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        tree_with(&world, &[]),
    );
    let (view, tree) = checks
        .open(&world.ctx, &TreeId::new("tree-01").unwrap())
        .unwrap();
    let family = &view.settings.manifest.families["rust"].family;
    let unknown = keyed(&world, &checks);
    assert!(
        !unknown.reads.may_hit(),
        "no list is kept before the first run"
    );

    let dir = view.reads_dir().unwrap();
    fs::write(dir.join("1-a"), "core\ta\tdata/opened.json\n").unwrap();
    let reported = Reported {
        check: unknown.listed.check.clone(),
        outcome: Outcome::Pass,
        at: None,
        message: None,
        reason: None,
        interrupted: false,
        cost: None,
    };
    view.note_run_reads(&dir, "rust", std::slice::from_ref(&unknown), &[reported]);
    // Another family, whose run recorded nothing, stores its results first.
    assert!(view.rekey(&world.ctx, &tree, family, &mut []).is_empty());

    let mut finals = vec![(
        unknown.clone(),
        Outcome::Pass,
        None,
        None,
        ignite_core::protocol::hub::ResultCost::default(),
        None,
    )];
    let unkeyed = view.rekey(&world.ctx, &tree, family, &mut finals);
    assert!(unkeyed.is_empty(), "the check's list was lost: {unkeyed:?}");
    let mut opened = unknown.inputs.to_vec();
    opened.push(("data/opened.json".to_owned(), oid('a')));
    opened.sort();
    assert_eq!(finals[0].0.key.hash, view.hash(family, &opened, None));
    // The list was kept, so the next run keys the check as its result was stored.
    let next = keyed(&world, &checks);
    assert!(next.reads.may_hit());
    assert_eq!(next.key, finals[0].0.key);
}
