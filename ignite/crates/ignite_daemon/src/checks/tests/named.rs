//! `ignite test <names>` when a family it needs cannot be listed.

use super::*;

use ignite_core::traits::BuildResult;
use std::fs;

/// A failed build of the product a family's `list` needs leaves that family unlisted, so a word
/// that matches no listed check may still name one of its checks. On 2026-12-01 a compile error
/// in the Rust test build made `ignite test` answer `no check matches <name>` within seconds
/// for every Rust test, by its bare name or its `rust:` path, and the failed build went unseen.
#[test]
fn test_reports_a_failed_listing_build_instead_of_refusing_the_names() {
    let world = jsonl_world();
    let request = |args: &[&str]| Request {
        verb: "test".to_owned(),
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        cwd: world.dir.join("sub"),
        session: None,
        wait_s: 1,
        pid: None,
    };
    let verb = TestVerb {
        checks: world.checks.clone(),
        express: None,
    };
    let reply = verb.run(&world.ctx, &request(&["it:b"]));
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    // The tree changes, so no kept listing serves it, and the product every family's `list`
    // needs no longer builds.
    world
        .git
        .set_object("src", Oid::new("e".repeat(40)).unwrap());
    world.builds.script(
        &TreeId::new("tree-01").unwrap(),
        "deps",
        BuildResult::Failed {
            output: world.dir.join("deps.log"),
            usage: Usage::default(),
        },
    );

    for word in ["unit:a", "b"] {
        let reply = verb.run(&world.ctx, &request(&[word]));
        assert_eq!(reply.exit, Exit::CheckFailed, "{word}: {}", reply.text);
        assert!(
            !reply.text.contains("no check matches"),
            "{word}: {}",
            reply.text
        );
        assert!(
            reply.text.contains("BUILD    deps failed"),
            "{}",
            reply.text
        );
        assert!(
            reply
                .text
                .contains("UNLISTED unit: listing it needs deps, which failed to build"),
            "{}",
            reply.text
        );
        assert!(
            reply
                .text
                .contains(&format!("unknown  {word} matched no listed check")),
            "{}",
            reply.text
        );
    }
}

/// Two `nextest` families in two workspaces and a family whose listing needs a third product,
/// none of them ever listed on this machine.
const THREE_WORKSPACES: &str = r#"
[product.game-tests]
build = "make game"
dir = "game"
inputs = ["crate-closure"]
outputs = ["game/target"]

[product.tool-tests]
build = "make tool"
dir = "tool"
inputs = ["crate-closure"]
outputs = ["tool/target"]

[product.app]
build = "make app"
inputs = ["app"]
outputs = ["out"]

[family.game]
kind = "regression"
adapter = "nextest"
platforms = "any"
needs = ["game-tests"]
list = "cargo nextest list {packages} --message-format json"
run = "cargo nextest run {packages} --message-format libtest-json-plus"
inputs = ["crate-closure"]

[family.tool]
kind = "regression"
adapter = "nextest"
platforms = "any"
needs = ["tool-tests"]
list = "cargo nextest list --workspace --message-format json"
run = "cargo nextest run --workspace --message-format libtest-json-plus"
inputs = ["crate-closure"]

[family.screens]
kind = "regression"
adapter = "jsonl"
platforms = "any"
needs = ["app"]
list = "lister"
run = "runner {checks}"
inputs = ["app"]
"#;

/// A tree of [`THREE_WORKSPACES`] whose `core` package defines `a_game_test` and whose `kit`
/// package defines `a_tool_test`, on a machine that has never listed any family, with the verb
/// that tests it.
fn three_workspaces() -> (World, TestVerb) {
    three_workspaces_where_core_needs(&[])
}

/// [`three_workspaces`], with `core` depending by path on the package directories `deps`.
fn three_workspaces_where_core_needs(deps: &[&str]) -> (World, TestVerb) {
    let world = world(THREE_WORKSPACES, &[], FakeHistory::default());
    let package = |name: &str, dir: &str, workspace: &str| ignite_core::inputs::Package {
        name: name.to_owned(),
        dir: dir.to_owned(),
        dep_dirs: if name == "core" {
            deps.iter().map(|d| (*d).to_owned()).collect()
        } else {
            Vec::new()
        },
        runtime_dep_dirs: Vec::new(),
        workspace: workspace.to_owned(),
        root: workspace.to_owned(),
    };
    let files = [
        "game/core/src/lib.rs",
        "tool/kit/src/lib.rs",
        "app/screens.json",
    ];
    let trees = FakeTrees {
        tracked: files.map(str::to_owned).to_vec(),
        graph: CrateGraph {
            packages: vec![
                package("core", "game/core", "game"),
                package("kit", "tool/kit", "tool"),
            ],
        },
        ..FakeTrees::new(&world.dir, &[])
    };
    let init = std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(&world.dir)
        .status()
        .unwrap();
    assert!(init.success());
    for file in files {
        fs::create_dir_all(world.dir.join(file).parent().unwrap()).unwrap();
    }
    fs::write(world.dir.join(files[0]), "#[test]\nfn a_game_test() {}\n").unwrap();
    fs::write(world.dir.join(files[1]), "#[test]\nfn a_tool_test() {}\n").unwrap();
    fs::write(world.dir.join(files[2]), "[]\n").unwrap();
    for (path, digit) in [("game/core", "b"), ("tool/kit", "c"), ("app", "d")] {
        world
            .git
            .set_object(path, Oid::new(digit.repeat(40)).unwrap());
    }
    let verb = TestVerb {
        checks: daemon(
            &world,
            ignite_store::local::open_in_memory().unwrap(),
            trees,
        ),
        express: None,
    };
    (world, verb)
}

fn test_request(world: &World, words: &[&str]) -> Request {
    Request {
        verb: "test".to_owned(),
        args: words.iter().map(|w| (*w).to_owned()).collect(),
        cwd: world.dir.join("sub"),
        session: None,
        wait_s: 1,
        pid: None,
    }
}

/// `ignite test` of one test by its bare name, on a machine that has never listed any family,
/// builds only the products of the family whose packages define the test. In a cloud container
/// on 2026-12-11, `ignite test` of five of Ignite's own tests spent 1,218 s building every
/// family's products to list them (the client's tests, the game's Rust tests and the client)
/// before the tests ran in 2 s.
#[test]
fn a_test_name_builds_only_the_family_whose_packages_define_it() {
    let (world, verb) = three_workspaces();
    *world.launcher.listing.lock().unwrap() = r#"{"rust-suites": {"kit": {"binary-id": "kit", "binary-name": "kit", "package-name": "kit", "testcases": {"a_tool_test": {"ignored": false, "filter-match": {"status": "matches"}}}}}}"#.to_owned();
    *world.launcher.nextest_run.lock().unwrap() =
        "{\"type\":\"test\",\"event\":\"ok\",\"name\":\"kit::kit$a_tool_test\"}\n".to_owned();

    let reply = verb.run(&world.ctx, &test_request(&world, &["a_tool_test"]));

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    let ran = reply.json.as_ref().unwrap()["outcomes"].clone();
    assert_eq!(ran[0]["check"], "tool:kit::a_tool_test", "{}", reply.text);
    let built: Vec<String> = world
        .builds
        .requests()
        .into_iter()
        .map(|(_, product, _)| product)
        .collect();
    assert!(
        built.iter().all(|product| product == "tool-tests"),
        "{built:?}"
    );
    let listed = world.launcher.commands("cargo");
    let listed: Vec<_> = listed.iter().filter(|args| args[2] == "list").collect();
    assert_eq!(
        listed.len(),
        1,
        "only the tool family is listed: {listed:?}"
    );
    assert_eq!(world.launcher.commands("lister").len(), 0);
}

/// A test defined in a package of one workspace is not sought in another workspace whose members
/// depend on that package by path, and that workspace's test build is never asked to select it.
/// A family's crate closure holds such a package, so `ignite test` of a name found in one of the
/// game's card crates asked the client's test build for `-p` that card crate; Cargo refused it
/// as no member of the client's workspace, and the client tests asked for never ran.
#[test]
fn a_test_name_selects_no_package_outside_a_familys_workspace() {
    let (world, verb) = three_workspaces_where_core_needs(&["tool/kit"]);
    *world.launcher.listing.lock().unwrap() = r#"{"rust-suites": {"kit": {"binary-id": "kit", "binary-name": "kit", "package-name": "kit", "testcases": {"a_tool_test": {"ignored": false, "filter-match": {"status": "matches"}}}}}}"#.to_owned();
    *world.launcher.nextest_run.lock().unwrap() =
        "{\"type\":\"test\",\"event\":\"ok\",\"name\":\"kit::kit$a_tool_test\"}\n".to_owned();

    let reply = verb.run(&world.ctx, &test_request(&world, &["a_tool_test"]));

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    let requests = world.builds.requests();
    assert!(
        requests
            .iter()
            .all(|(_, product, packages)| product == "tool-tests"
                && packages.iter().all(|p| p == "kit")),
        "only the tool workspace builds: {requests:?}"
    );
}

/// When the build that listing a test's family needs fails, `ignite test` reports it and builds
/// nothing more to look for the name in the families whose listing needs a build of their own.
/// Between 2026-12-09 and 2026-12-11, after a compile error in the game's Rust tests, such runs
/// went on to build the client, its test binaries and the scenario dump, 16,484 CPU-s on two
/// machines, and ran no check.
#[test]
fn a_failed_listing_build_lists_no_family_that_needs_another_build() {
    let (world, verb) = three_workspaces();
    world.builds.script(
        &TreeId::new("tree-01").unwrap(),
        "tool-tests",
        BuildResult::Failed {
            output: world.dir.join("tool.log"),
            usage: Usage::default(),
        },
    );

    let reply = verb.run(&world.ctx, &test_request(&world, &["a_tool_test"]));

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    let built: Vec<String> = world
        .builds
        .requests()
        .into_iter()
        .map(|(_, product, _)| product)
        .collect();
    assert_eq!(built, ["tool-tests"], "{}", reply.text);
    assert_eq!(world.launcher.commands("lister").len(), 0);
    for line in [
        "UNLISTED tool: listing it needs tool-tests, which failed to build",
        "unknown  a_tool_test matched no listed check",
        "deferred screens not listed while that build fails; \
         `ignite test screens:a_tool_test` lists it now",
    ] {
        assert!(reply.text.contains(line), "{line}\n{}", reply.text);
    }

    // A word with the family's prefix lists it at once.
    *world.launcher.listing.lock().unwrap() = "{\"check\": \"screens:a_tool_test\"}\n".to_owned();
    let reply = verb.run(&world.ctx, &test_request(&world, &["screens:a_tool_test"]));
    assert_eq!(world.launcher.commands("lister").len(), 1, "{}", reply.text);
}
