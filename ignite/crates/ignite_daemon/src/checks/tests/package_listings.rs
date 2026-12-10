//! A change to one card file built eight products in the landing gate only to list families
//! whose checks it could not change. A family that sets `listing_ignores_comments` keeps its
//! listing across a change that only edits comments, and a `nextest` family that misses its
//! kept listing reuses its newest listing for every package whose test names cannot have
//! changed, listing and building only the others.

use super::*;
use crate::checks::package_listings::Reuse;

const PACKAGES: &str = r#"
[product.deps]
build = "make deps"
inputs = ["game"]
outputs = ["out"]

[family.unit]
kind = "regression"
adapter = "jsonl"
platforms = "any"
needs = ["deps"]
list_needs = []
list = "lister"
run = "runner {checks}"
inputs = ["game"]
listing_ignores_comments = true

[family.rs]
kind = "regression"
adapter = "nextest"
platforms = ["macos"]
needs = ["deps"]
list = "cargo nextest list {packages} --message-format json"
run = "cargo nextest run {packages} --message-format libtest-json-plus"
inputs = ["crate-closure"]
listing_ignores_comments = true
"#;

const CARDS_V1: &str = "//! The cards.\npub fn exile() {}\n";
/// [`CARDS_V1`] with another comment and layout, and no other change.
const CARDS_COMMENTED: &str = "//! The cards, each in a file.\n\n/// Exiles.\npub fn exile() { }\n";
/// [`CARDS_V1`] with a change to its code.
const CARDS_CODE: &str = "//! The cards.\npub fn exile() { let _ = 1; }\n";

/// A listing of both packages' tests, `core::a` and `cards::b`, after the `unit` family's.
fn both_packages() -> String {
    format!(
        "{{\"check\": \"unit:a\"}}\n{}\n",
        r#"{"rust-suites": {"core": {"binary-id": "core", "binary-name": "core", "package-name": "core", "testcases": {"a": {"ignored": false, "filter-match": {"status": "matches"}}}}, "cards": {"binary-id": "cards", "binary-name": "cards", "package-name": "cards", "testcases": {"b": {"ignored": false, "filter-match": {"status": "matches"}}}}}}"#
    )
}

/// A listing of the `cards` package alone, with a test it gained, `cards::c`.
fn cards_only() -> String {
    format!(
        "{{\"check\": \"unit:a\"}}\n{}\n",
        r#"{"rust-suites": {"cards": {"binary-id": "cards", "binary-name": "cards", "package-name": "cards", "testcases": {"b": {"ignored": false, "filter-match": {"status": "matches"}}, "c": {"ignored": false, "filter-match": {"status": "matches"}}}}}}"#
    )
}

/// A successful nextest listing of a package with no test binaries.
const NO_PACKAGE_TESTS: &str =
    "{\"check\": \"unit:a\"}\n{\"test-count\": 0, \"rust-suites\": {}}\n";

/// Writes the workspace with `cards` as the cards package's source, and gives git an object ID
/// for every file and directory, from `version` for those the cards file changes.
fn write_workspace(world: &World, cards: &str, version: char) {
    let files = [
        ("game/Cargo.toml", "[workspace]\n"),
        ("game/Cargo.lock", "version = 4\n"),
        ("game/core/Cargo.toml", "[package]\n"),
        ("game/core/src/lib.rs", "pub fn core() {}\n"),
        ("game/cards/Cargo.toml", "[package]\n"),
        ("game/cards/src/lib.rs", cards),
    ];
    for (path, text) in files {
        let file = world.dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        let c = if path == "game/cards/src/lib.rs" {
            version
        } else {
            'a'
        };
        world
            .git
            .set_object(path, Oid::new(c.to_string().repeat(40)).unwrap());
    }
    for (dir, c) in [
        ("game", version),
        ("game/cards", version),
        ("game/core", 'a'),
    ] {
        world
            .git
            .set_object(dir, Oid::new(c.to_string().repeat(40)).unwrap());
    }
}

fn workspace_world() -> (World, Arc<Checks>) {
    let world = world(PACKAGES, &[], FakeHistory::default());
    write_workspace(&world, CARDS_V1, 'b');
    *world.launcher.listing.lock().unwrap() = both_packages();
    let trees = workspace_trees(&world, &[]);
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        trees,
    );
    (world, checks)
}

fn workspace_trees(world: &World, extra: &[&str]) -> FakeTrees {
    let package = |name: &str, deps: &[&str]| ignite_core::inputs::Package {
        name: name.to_owned(),
        dir: format!("game/{name}"),
        dep_dirs: deps.iter().map(|d| format!("game/{d}")).collect(),
        runtime_dep_dirs: deps.iter().map(|d| format!("game/{d}")).collect(),
        workspace: "game".to_owned(),
        root: "game".to_owned(),
    };
    let mut trees = FakeTrees::new(&world.dir, &[]);
    trees.tracked = [
        "game/Cargo.toml",
        "game/Cargo.lock",
        "game/core/Cargo.toml",
        "game/core/src/lib.rs",
        "game/cards/Cargo.toml",
        "game/cards/src/lib.rs",
    ]
    .into_iter()
    .chain(extra.iter().copied())
    .map(str::to_owned)
    .collect();
    trees.graph = CrateGraph {
        packages: vec![package("core", &[]), package("cards", &["core"])],
    };
    trees
}

/// Lists and keys every family as the landing gate does, and returns the checks it found.
fn gate_listing(world: &World, checks: &Checks) -> Vec<String> {
    let tree = checks
        .open(&world.ctx, &TreeId::new("tree-01").unwrap())
        .unwrap()
        .1;
    let among: Vec<_> = checks.families().collect();
    let mut run = CheckRun::default();
    let cold = |_: &str, _: &ignite_core::manifest::Family| false;
    let prepared = checks.prepare_gate(&world.ctx, &tree, &among, &options(false), &mut run, &cold);
    assert!(run.incomplete_families.is_empty(), "{run:?}");
    let mut names: Vec<String> = prepared
        .iter()
        .flat_map(|p| p.keyed.iter().map(|k| k.listed.check.as_str().to_owned()))
        .collect();
    names.sort();
    names
}

fn list_commands(world: &World) -> Vec<Vec<String>> {
    let runs = world.launcher.runs.lock().unwrap();
    runs.iter()
        .filter(|s| s.args[0] == "lister" || (s.args[0] == "cargo" && s.args[2] == "list"))
        .map(|s| s.args.clone())
        .collect()
}

#[test]
fn a_change_to_comments_alone_lists_nothing_and_builds_nothing() {
    let (world, checks) = workspace_world();
    let first = gate_listing(&world, &checks);
    assert_eq!(first, ["rs:cards::b", "rs:core::a", "unit:a"]);
    let (listed, built) = (list_commands(&world).len(), world.builds.requests().len());

    write_workspace(&world, CARDS_COMMENTED, 'c');
    assert_eq!(gate_listing(&world, &checks), first);
    assert_eq!(list_commands(&world).len(), listed, "nothing was listed");
    assert_eq!(world.builds.requests().len(), built, "nothing was built");

    // A change to the code lists the `jsonl` family again, which cannot be listed by package.
    write_workspace(&world, CARDS_CODE, 'd');
    gate_listing(&world, &checks);
    let lists = list_commands(&world);
    assert!(
        lists[listed..].iter().any(|args| args[0] == "lister"),
        "{lists:?}"
    );
}

#[test]
fn a_change_to_one_package_lists_and_builds_that_package_alone() {
    let (world, checks) = workspace_world();
    gate_listing(&world, &checks);
    let (listed, built) = (list_commands(&world).len(), world.builds.requests().len());

    write_workspace(&world, CARDS_CODE, 'd');
    *world.launcher.listing.lock().unwrap() = cards_only();
    let names = gate_listing(&world, &checks);
    assert_eq!(
        names,
        ["rs:cards::b", "rs:cards::c", "rs:core::a", "unit:a"],
        "the cards package's tests are listed again, the core package's kept"
    );
    let cargo: Vec<_> = list_commands(&world)[listed..]
        .iter()
        .filter(|args| args[0] == "cargo")
        .cloned()
        .collect();
    assert_eq!(cargo.len(), 1, "{cargo:?}");
    assert_eq!(&cargo[0][3..5], ["-p", "cards"]);
    let requests = world.builds.requests();
    let new: Vec<&Vec<String>> = requests[built..].iter().map(|r| &r.2).collect();
    assert_eq!(
        new,
        [&vec!["cards".to_owned()]],
        "only the cards package was built"
    );

    // The merged listing is kept: the same tree lists nothing again.
    let listed = list_commands(&world).len();
    assert_eq!(gate_listing(&world, &checks), names);
    assert_eq!(list_commands(&world).len(), listed);
}

#[test]
fn a_package_with_no_tests_leaves_the_other_packages_listed() {
    let (world, checks) = workspace_world();
    assert_eq!(
        gate_listing(&world, &checks),
        ["rs:cards::b", "rs:core::a", "unit:a"]
    );
    let listed = list_commands(&world).len();

    write_workspace(&world, CARDS_CODE, 'd');
    *world.launcher.listing.lock().unwrap() = NO_PACKAGE_TESTS.to_owned();
    let names = gate_listing(&world, &checks);
    assert_eq!(names, ["rs:core::a", "unit:a"]);
    let lists = list_commands(&world);
    assert!(
        lists[listed..]
            .iter()
            .any(|args| args.windows(2).any(|pair| pair == ["-p", "cards"]))
    );

    // The empty package result is merged and kept, so it need not be listed again.
    assert_eq!(gate_listing(&world, &checks), names);
    assert_eq!(list_commands(&world).len(), lists.len());
}

#[test]
fn a_merge_with_no_tests_checks_the_whole_family() {
    let (world, checks) = workspace_world();
    *world.launcher.listing.lock().unwrap() = cards_only();
    assert_eq!(
        gate_listing(&world, &checks),
        ["rs:cards::b", "rs:cards::c", "unit:a"]
    );
    let listed = list_commands(&world).len();

    write_workspace(&world, CARDS_CODE, 'd');
    *world.launcher.listing.lock().unwrap() = NO_PACKAGE_TESTS.to_owned();
    let tree = TreeId::new("tree-01").unwrap();
    let set = checks.regression_checks(&world.ctx, &tree).unwrap();
    assert_eq!(set.unlisted.len(), 1);
    assert_eq!(set.unlisted[0].name, name("rs:listing"));

    let lists = list_commands(&world);
    assert!(lists[listed..].iter().any(|args| {
        args.first().is_some_and(|arg| arg == "cargo")
            && args.iter().any(|arg| arg == "--workspace")
    }));
}

#[test]
fn compile_inputs_relist_only_the_package_that_read_them() {
    let manifest =
        format!("{PACKAGES}\n[family.rs.package_inputs]\ncards = [\"data/decks.json\"]\n").replace(
            r#"inputs = ["crate-closure"]"#,
            r#"inputs = ["crate-closure", "data/tuning.json", ".cargo/config.toml"]
listing_uses_compile_inputs = true"#,
        );
    let world = world(&manifest, &[], FakeHistory::default());
    write_workspace(&world, CARDS_V1, 'b');
    for (path, text) in [
        ("data/tuning.json", "{}\n"),
        ("data/decks.json", "{}\n"),
        ("data/embedded.json", "{}\n"),
        (".cargo/config.toml", "[build]\n"),
    ] {
        let file = world.dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        world
            .git
            .set_object(path, Oid::new("a".repeat(40)).unwrap());
    }
    let deps = world.dir.join("out/debug/deps");
    fs::create_dir_all(&deps).unwrap();
    fs::write(
        deps.join("cards-123.d"),
        "out/debug/deps/cards-123: game/cards/src/lib.rs data/embedded.json\n",
    )
    .unwrap();
    *world.launcher.listing.lock().unwrap() = both_packages();
    let trees = workspace_trees(
        &world,
        &[
            "data/tuning.json",
            "data/decks.json",
            "data/embedded.json",
            ".cargo/config.toml",
        ],
    );
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        trees,
    );

    let first = gate_listing(&world, &checks);
    assert_eq!(first, ["rs:cards::b", "rs:core::a", "unit:a"]);
    let (listed, built) = (list_commands(&world).len(), world.builds.requests().len());

    // Changing runtime data in family.inputs or package_inputs reuses the whole listing and
    // builds no test binaries.
    fs::write(world.dir.join("data/tuning.json"), "{\"v\":2}\n").unwrap();
    fs::write(world.dir.join("data/decks.json"), "{\"v\":2}\n").unwrap();
    world
        .git
        .set_object("data/tuning.json", Oid::new("e".repeat(40)).unwrap());
    world
        .git
        .set_object("data/decks.json", Oid::new("e".repeat(40)).unwrap());
    assert_eq!(gate_listing(&world, &checks), first);
    assert_eq!(list_commands(&world).len(), listed, "nothing was listed");
    assert_eq!(world.builds.requests().len(), built, "nothing was built");

    // This data is embedded in the cards binary. List and build that package alone.
    fs::write(world.dir.join("data/embedded.json"), "{\"v\":2}\n").unwrap();
    world
        .git
        .set_object("data/embedded.json", Oid::new("f".repeat(40)).unwrap());
    *world.launcher.listing.lock().unwrap() = cards_only();
    let second = gate_listing(&world, &checks);
    assert_eq!(
        second,
        ["rs:cards::b", "rs:cards::c", "rs:core::a", "unit:a"]
    );
    let lists = list_commands(&world);
    assert_eq!(lists.len(), listed + 1);
    assert!(lists[listed].windows(2).any(|args| args == ["-p", "cards"]));
    let builds = world.builds.requests();
    assert_eq!(builds.len(), built + 1);
    assert_eq!(builds[built].2, ["cards"]);

    // Changing .cargo/config.toml can change cfg-gated tests, so it re-lists.
    fs::write(
        world.dir.join(".cargo/config.toml"),
        "[build]\nrustflags = []\n",
    )
    .unwrap();
    world
        .git
        .set_object(".cargo/config.toml", Oid::new("f".repeat(40)).unwrap());
    *world.launcher.listing.lock().unwrap() = both_packages();
    assert_eq!(gate_listing(&world, &checks), first);
    assert!(
        world.builds.requests()[built + 1..]
            .iter()
            .any(|(_, _, packages)| packages == &["cards", "core"]),
        "Cargo configuration should relist both packages"
    );
}

/// [`workspace_world`] with a third member, `tools`, that depends on neither `core` nor `cards`
/// (`cards` depends on `core`), after the landing gate has listed every family once.
fn three_member_world() -> (World, Arc<Checks>) {
    let world = world(PACKAGES, &[], FakeHistory::default());
    write_workspace(&world, CARDS_V1, 'b');
    for (path, text) in [
        ("game/tools/Cargo.toml", "[package]\n"),
        ("game/tools/src/lib.rs", "pub fn tools() {}\n"),
    ] {
        let file = world.dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        world
            .git
            .set_object(path, Oid::new("a".repeat(40)).unwrap());
    }
    world
        .git
        .set_object("game/tools", Oid::new("a".repeat(40)).unwrap());
    *world.launcher.listing.lock().unwrap() = both_packages();
    let mut trees = workspace_trees(&world, &["game/tools/Cargo.toml", "game/tools/src/lib.rs"]);
    trees.graph.packages.push(ignite_core::inputs::Package {
        name: "tools".to_owned(),
        dir: "game/tools".to_owned(),
        dep_dirs: Vec::new(),
        runtime_dep_dirs: Vec::new(),
        workspace: "game".to_owned(),
        root: "game".to_owned(),
    });
    let checks = daemon(
        &world,
        ignite_store::local::open_in_memory().unwrap(),
        trees,
    );
    gate_listing(&world, &checks);
    (world, checks)
}

/// Gives `path` new text and a new object ID, and `dir`, the directory git hashes it under
/// (when any), a new object ID too.
fn change_file(world: &World, path: &str, dir: Option<&str>, text: &str, version: char) {
    fs::write(world.dir.join(path), text).unwrap();
    let oid = Oid::new(version.to_string().repeat(40)).unwrap();
    world.git.set_object(path, oid.clone());
    if let Some(dir) = dir {
        world.git.set_object(dir, oid);
    }
}

/// What the tree can reuse of the `rs` family's newest listing: `None` for a whole listing,
/// `Some(vec![])` for the listing as it is, otherwise the packages to list again.
fn changed_packages(world: &World, checks: &Checks) -> Option<Vec<String>> {
    let (checks, tree) = checks
        .open(&world.ctx, &TreeId::new("tree-01").unwrap())
        .unwrap();
    let family = checks
        .families()
        .find(|(name, _)| *name == "rs")
        .unwrap()
        .1
        .clone();
    match checks.reuse(&world.ctx, &tree, "rs", &family)? {
        Reuse::Whole(_) => Some(Vec::new()),
        Reuse::Partial { changed, .. } => Some(changed),
    }
}

#[test]
fn a_new_dependency_of_one_member_lists_that_member_alone() {
    let (world, checks) = three_member_world();
    let manifest = "[package]\n[dependencies]\nlibc = \"0.2\"\n";
    change_file(
        &world,
        "game/tools/Cargo.toml",
        Some("game/tools"),
        manifest,
        'd',
    );
    change_file(
        &world,
        "game/Cargo.lock",
        None,
        "version = 4\n# libc\n",
        'd',
    );
    assert_eq!(
        changed_packages(&world, &checks),
        Some(vec!["tools".to_owned()])
    );
}

#[test]
fn a_dependent_manifest_lists_the_packages_whose_features_it_can_enable() {
    let (world, checks) = three_member_world();
    let manifest = "[package]\n[dependencies]\ncore = { features = [\"x\"] }\n";
    change_file(
        &world,
        "game/cards/Cargo.toml",
        Some("game/cards"),
        manifest,
        'd',
    );
    assert_eq!(
        changed_packages(&world, &checks),
        Some(vec!["cards".to_owned(), "core".to_owned()])
    );
}

#[test]
fn a_lock_file_change_alone_reuses_the_listing_whole() {
    let (world, checks) = three_member_world();
    change_file(
        &world,
        "game/Cargo.lock",
        None,
        "version = 4\n# bump\n",
        'd',
    );
    assert_eq!(changed_packages(&world, &checks), Some(Vec::new()));
}

#[test]
fn a_root_manifest_change_lists_every_package() {
    let (world, checks) = three_member_world();
    change_file(
        &world,
        "game/Cargo.toml",
        None,
        "[workspace]\nresolver = \"3\"\n",
        'd',
    );
    assert_eq!(
        changed_packages(&world, &checks),
        Some(vec![
            "cards".to_owned(),
            "core".to_owned(),
            "tools".to_owned()
        ])
    );
}
