//! Per-check digest-change gating and required-platform enforcement across Linux and macOS.

use ignite_core::ids::InputHash;
use ignite_core::manifest::InputPattern;
use ignite_core::protocol::hub::{ListingKey, StoredListing};

use super::*;
use crate::checks::listings::Kept;

const FAULT_MANIFEST: &str = r#"
[family.ui]
kind = "regression"
adapter = "jsonl"
platforms = ["macos", "windows", "linux"]
defer_platforms = ["windows", "linux"]
digest_changes_run_in_gate = true
digest_inputs = ["data/core.json"]
list = "lister"
run = "runner {checks}"
inputs = ["src", "data/core.json"]
"#;

fn setup(os: Os) -> World {
    let mut w = world(FAULT_MANIFEST, &["data/core.json"], FakeHistory::default());
    // High threshold and zero budget so nothing runs by score; only forced checks run.
    w.ctx.config.gate.threshold = 0.5;
    w.ctx.config.gate.seconds = 0.0;
    let base_commit = Commit::new("ba5e123").unwrap();
    let src_oid = Oid::new("a".repeat(40)).unwrap();
    let base_faults = Oid::new("1".repeat(40)).unwrap();
    let new_faults = Oid::new("2".repeat(40)).unwrap();
    w.git.set_object("src", src_oid.clone());
    w.git.set_object("data/core.json", new_faults);
    w.git.set_object_at(&base_commit, "src", src_oid.clone());
    w.git
        .set_object_at(&base_commit, "data/core.json", base_faults.clone());
    if os != Os::Macos {
        let mut settings = w.checks.settings.clone();
        settings.os = os;
        w.checks = Arc::new(w.checks.with_settings(settings));
    }
    // Seed the base commit's kept listing on the hub (published by macOS) with scene-a and scene-b
    // both holding allowances.
    let family = &w.checks.settings.manifest.families["ui"].family;
    let mut base_ids = vec![
        ("data/core.json".to_owned(), base_faults),
        ("src".to_owned(), src_oid),
    ];
    base_ids.sort();
    let base_hash = w.checks.hash_for(family, &base_ids, None, Some(Os::Macos));
    let base_kept = Kept {
        checks: vec![
            Listed {
                check: name("ui:scene-a"),
                package: None,
                target: None,
                inputs: Vec::new(),
                digest: Some("allow-1".to_owned()),
                refused: None,
            },
            Listed {
                check: name("ui:scene-b"),
                package: None,
                target: None,
                inputs: Vec::new(),
                digest: Some("allow-2".to_owned()),
                refused: None,
            },
        ],
        sources: ignite_core::ids::InputHash::new("0".repeat(64)).unwrap(),
        reads: None,
        packages: None,
    };
    let text = serde_json::to_string(&base_kept).unwrap();
    w.hub
        .store_listing(&StoredListing {
            key: ListingKey {
                family: "ui".to_owned(),
                hash: base_hash,
            },
            listing: text,
        })
        .unwrap();

    // Candidate listing: scene-a's allowance was removed (digest changed to "none"); scene-b is
    // unchanged ("allow-2").
    *w.launcher.listing.lock().unwrap() = [
        r#"{"check": "ui:scene-a", "digest": "none"}"#,
        r#"{"check": "ui:scene-b", "digest": "allow-2"}"#,
    ]
    .join("\n");
    w
}

fn macos_result_key(w: &World, check: &str, digest: &str) -> ResultKey {
    let family = &w.checks.settings.manifest.families["ui"].family;
    let mut ids = vec![
        (
            "data/core.json".to_owned(),
            Oid::new("2".repeat(40)).unwrap(),
        ),
        ("src".to_owned(), Oid::new("a".repeat(40)).unwrap()),
    ];
    ids.sort();
    ResultKey {
        check: name(check),
        hash: w
            .checks
            .hash_for(family, &ids, Some(digest), Some(Os::Macos)),
        platform: Some(Os::Macos),
    }
}

fn store_platform_result(w: &World, key: ResultKey, outcome: Outcome, output: Option<&str>) {
    w.hub
        .store(&[NewResult {
            key,
            outcome,
            machine: MachineId::new("mac-1").unwrap(),
            record: ignite_core::ids::RecordId(1),
            output: output.map(str::to_owned),
            cost: ignite_core::protocol::hub::ResultCost::default(),
            areas: Vec::new(),
            stage: None,
        }])
        .unwrap();
}

#[test]
fn removing_an_allowance_selects_only_that_scene_on_macos_with_zero_history() {
    let w = setup(Os::Macos);
    let tree = TreeId::new("tree-01").unwrap();

    // First gate run selects only ui:scene-a; ui:scene-b stays unscored/unrun.
    let first = w.checks.gate(&w.ctx, &tree, &options(false));
    assert!(first.run.passed(), "{:?}", first.run.failures);
    assert_eq!(first.run.outcomes, [(name("ui:scene-a"), Outcome::Pass)]);
    assert_eq!(first.left, 1);

    // A second gate run after the candidate listing is cached still selects ui:scene-a against
    // the base commit's listing (answered from cache).
    let second = w.checks.gate(&w.ctx, &tree, &options(false));
    assert!(second.run.passed(), "{:?}", second.run.failures);
    assert_eq!(second.run.outcomes, [(name("ui:scene-a"), Outcome::Pass)]);
    assert_eq!(second.run.from_cache, 1);
    assert_eq!(second.left, 1);
}

#[test]
fn linux_origin_landing_blocks_when_macos_reproduces_the_changed_scene() {
    let w = setup(Os::Linux);
    let tree = TreeId::new("tree-01").unwrap();

    // Store a macOS failure reproduction for scene-a on the hub.
    store_platform_result(
        &w,
        macos_result_key(&w, "ui:scene-a", "none"),
        Outcome::Fail,
        Some("reachable fault reproduced on macOS"),
    );

    let gated = w.checks.gate(&w.ctx, &tree, &options(false));
    assert!(!gated.run.passed());
    assert_eq!(gated.run.outcomes, [(name("ui:scene-a"), Outcome::Fail)]);
    assert_eq!(gated.run.failures.len(), 1);
    let message = gated.run.failures[0].message.as_deref().unwrap_or("");
    assert!(
        message.contains("failed on required platform macos"),
        "{message}"
    );
    assert!(
        message.contains("reachable fault reproduced on macOS"),
        "{message}"
    );
    // Foreign-platform failures must not be sent to local Linux baseline comparison.
    assert!(gated.confirmed_failures().is_none());
    // Unchanged scene-b is not required.
    assert_eq!(gated.left, 1);
}

#[test]
fn linux_origin_landing_requires_macos_pass_for_changed_scene_only() {
    let w = setup(Os::Linux);
    let tree = TreeId::new("tree-01").unwrap();

    // Without a macOS pass on the hub, Linux blocks the landing and instructs --needs macos.
    let missing = w.checks.gate(&w.ctx, &tree, &options(false));
    assert!(!missing.run.passed());
    assert_eq!(
        missing.run.outcomes,
        [(name("ui:scene-a"), Outcome::Incomplete)]
    );
    let message = missing.run.failures[0].message.as_deref().unwrap_or("");
    assert!(
        message.contains("ignite release --needs macos"),
        "{message}"
    );
    assert_eq!(missing.left, 1);

    // Once macOS records a Pass for scene-a (and nothing for unchanged scene-b), Linux passes.
    store_platform_result(
        &w,
        macos_result_key(&w, "ui:scene-a", "none"),
        Outcome::Pass,
        None,
    );
    let passed = w.checks.gate(&w.ctx, &tree, &options(false));
    assert!(passed.run.passed(), "{:?}", passed.run.failures);
    assert_eq!(passed.run.outcomes, [(name("ui:scene-a"), Outcome::Pass)]);
    assert_eq!(passed.left, 1);
}

const EXPORT_MANIFEST: &str = r#"
[family.replay]
kind = "regression"
adapter = "jsonl"
platforms = "any"
listing_ignores_comments = true
digest_inputs = ["cards/**"]
digest_changes_run_in_gate = true
digest_gate_inputs = { "replay:*/forge" = ["src/export.py"] }
list = "lister"
run = "runner {checks}"
inputs = ["src/export.py", "src/other.py"]
"#;

fn exporter_gate(changed: &[&str], keep_base: bool) -> World {
    exporter_gate_on(EXPORT_MANIFEST, changed, keep_base)
}

fn exporter_gate_on(manifest: &str, changed: &[&str], keep_base: bool) -> World {
    let mut w = world(manifest, changed, FakeHistory::default());
    w.ctx.config.gate.seconds = 0.0;
    w.ctx.config.gate.threshold = 0.5;
    let base = Commit::new("ba5e123").unwrap();
    let old_exporter = Oid::new("1".repeat(40)).unwrap();
    let other = Oid::new("2".repeat(40)).unwrap();
    let candidate_exporter = if changed.contains(&"src/export.py") {
        Oid::new("3".repeat(40)).unwrap()
    } else {
        old_exporter.clone()
    };
    w.git.set_object("src/export.py", candidate_exporter);
    w.git.set_object("src/other.py", other.clone());
    w.git
        .set_object_at(&base, "src/export.py", old_exporter.clone());
    w.git.set_object_at(&base, "src/other.py", other.clone());

    let card = "cards/card.rs";
    let card_before = "const OPTIONS: u8 = 1;";
    let card_after = if changed.contains(&card) {
        "const OPTIONS: u8 = 2;"
    } else {
        card_before
    };
    fs::create_dir(w.dir.join("cards")).unwrap();
    fs::write(w.dir.join(card), card_after).unwrap();
    let base_card = Oid::new("4".repeat(40)).unwrap();
    let candidate_card = if card_before == card_after {
        base_card.clone()
    } else {
        Oid::new("5".repeat(40)).unwrap()
    };
    w.git.set_object(card, candidate_card);
    w.git.set_object_at(&base, card, base_card);
    w.git.set_file(&base, card, card_before);
    w.git.set_object("cards", Oid::new("6".repeat(40)).unwrap());
    w.git
        .set_object_at(&base, "cards", Oid::new("7".repeat(40)).unwrap());
    let mut trees = FakeTrees::new(&w.dir, changed);
    trees.tracked = [card, "src/export.py", "src/other.py"]
        .map(str::to_owned)
        .to_vec();
    w.checks = daemon(&w, ignite_store::local::open_in_memory().unwrap(), trees);

    let cards_code = Checks::sources_hash(&[(
        card.to_owned(),
        ignite_core::rust_source::code_id(card_before),
    )]);
    let family = &w.checks.settings.manifest.families["replay"].family;
    let ids = [
        ("cards".to_owned(), Oid::new(cards_code.as_str()).unwrap()),
        ("src/export.py".to_owned(), old_exporter),
        ("src/other.py".to_owned(), other),
    ];
    let base_listing = serde_json::json!({
        "checks": [
            {"check": "replay:affected/forge", "digest": "before"},
            {"check": "replay:stable/forge", "digest": "same"},
            {"check": "replay:affected/xmage", "digest": "before"}
        ],
        "sources": "0".repeat(64),
    });
    if keep_base {
        w.hub
            .store_listing(&StoredListing {
                key: ListingKey {
                    family: "replay".to_owned(),
                    hash: w.checks.hash_for(family, &ids, None, None),
                },
                listing: base_listing.to_string(),
            })
            .unwrap();
    }
    *w.launcher.listing.lock().unwrap() = [
        r#"{"check": "replay:affected/forge", "digest": "after"}"#,
        r#"{"check": "replay:stable/forge", "digest": "same"}"#,
        r#"{"check": "replay:affected/xmage", "digest": "after"}"#,
    ]
    .join("\n");
    w
}

#[test]
fn exporter_edit_selects_only_changed_digests_and_reuses_exact_results() {
    let tree = TreeId::new("tree-01").unwrap();
    let affected = name("replay:affected/forge");
    for outcome in [Outcome::Pass, Outcome::Fail] {
        let w = exporter_gate(&["src/export.py"], true);
        if outcome == Outcome::Fail {
            w.launcher
                .script(affected.as_str(), &[Some("fail"), Some("fail")]);
        }

        let first = w.checks.gate(&w.ctx, &tree, &options(false));
        assert_eq!(first.run.outcomes, [(affected.clone(), outcome)]);
        assert_eq!((first.run.ran, first.run.from_cache, first.left), (1, 0, 2));

        let second = w.checks.gate(&w.ctx, &tree, &options(false));
        assert_eq!(second.run.outcomes, [(affected.clone(), outcome)]);
        assert_eq!(second.run.passed(), outcome == Outcome::Pass);
        assert_eq!(
            (second.run.ran, second.run.from_cache, second.left),
            (0, 1, 2)
        );
    }
}

#[test]
fn a_card_or_unrelated_edit_leaves_digest_changes_to_normal_selection() {
    let tree = TreeId::new("tree-01").unwrap();
    for changed in ["cards/card.rs", "src/other.py"] {
        let w = exporter_gate(&[changed], true);
        let gated = w.checks.gate(&w.ctx, &tree, &options(false));
        assert!(gated.run.outcomes.is_empty(), "{:?}", gated.run.outcomes);
        assert_eq!(gated.left, 3);
    }
}

#[test]
fn the_base_listing_uses_base_sources_when_the_exporter_and_card_both_change() {
    let w = exporter_gate(&["src/export.py", "cards/card.rs"], true);
    let tree = TreeId::new("tree-01").unwrap();
    let gated = w.checks.gate(&w.ctx, &tree, &options(false));
    assert_eq!(
        gated.run.outcomes,
        [(name("replay:affected/forge"), Outcome::Pass)]
    );
    assert_eq!(gated.left, 2);
}

#[test]
fn without_a_base_listing_a_retry_still_gates_the_exporter_scope() {
    let w = exporter_gate(&["src/export.py"], false);
    let tree = TreeId::new("tree-01").unwrap();
    let expected = [
        (name("replay:affected/forge"), Outcome::Pass),
        (name("replay:stable/forge"), Outcome::Pass),
    ];
    let first = w.checks.gate(&w.ctx, &tree, &options(false));
    assert_eq!(first.run.outcomes, expected);
    let second = w.checks.gate(&w.ctx, &tree, &options(false));
    assert_eq!(second.run.outcomes, expected);
    assert_eq!(second.run.from_cache, 2);
}

#[test]
fn without_a_base_listing_a_key_over_every_check_compares_with_the_latest_listing() {
    // Forcing every check of a large family because the base listing is missing would cost far
    // more than the gate's budget, so a `**` key falls back to the latest listing.
    let manifest = EXPORT_MANIFEST.replace(
        r#"{ "replay:*/forge" = ["src/export.py"] }"#,
        r#"{ "replay:*/forge" = ["src/export.py"], "**" = ["cards/**"] }"#,
    );
    let w = exporter_gate_on(&manifest, &["cards/card.rs"], false);
    let latest = serde_json::json!({
        "checks": [
            {"check": "replay:affected/forge", "digest": "before"},
            {"check": "replay:stable/forge", "digest": "same"},
            {"check": "replay:affected/xmage", "digest": "before"}
        ],
        "sources": "0".repeat(64),
    });
    w.checks
        .cache
        .store_unkept_listing("replay", &latest.to_string());
    let tree = TreeId::new("tree-01").unwrap();
    let gated = w.checks.gate(&w.ctx, &tree, &options(false));
    assert_eq!(
        gated.run.outcomes,
        [
            (name("replay:affected/forge"), Outcome::Pass),
            (name("replay:affected/xmage"), Outcome::Pass),
        ]
    );
    assert_eq!(gated.left, 1);
}

/// Two scenes whose digests come from their own profile files, a client build that embeds the
/// whole profile directory, and a layout file beside the profiles that every scene reads.
const PROFILE_MANIFEST: &str = r#"
[product.client]
build = "build-client"
inputs = ["data/client/**"]
outputs = ["out"]

[family.ui]
kind = "regression"
adapter = "jsonl"
platforms = "any"
needs = ["client"]
digest_inputs = ["data/client/a.json", "data/client/b.json"]
list = "lister"
run = "runner {checks}"
inputs = ["src"]
"#;

const PROFILE_FILES: [&str; 4] = [
    "src/a.py",
    "data/client/a.json",
    "data/client/b.json",
    "data/client/layout.toml",
];

/// A world on `manifest` whose tree tracks the profile files, with each file and directory at
/// object `0…`, and a daemon on it.
fn profile_world(manifest: &str) -> (World, Arc<Checks>) {
    let w = world(manifest, &[], FakeHistory::default());
    for path in PROFILE_FILES.iter().copied().chain(["data/client"]) {
        w.git.set_object(path, Oid::new("0".repeat(40)).unwrap());
    }
    let mut trees = FakeTrees::new(&w.dir, &[]);
    trees.tracked = PROFILE_FILES.map(str::to_owned).to_vec();
    let checks = daemon(&w, ignite_store::local::open_in_memory().unwrap(), trees);
    (w, checks)
}

/// Lists the scenes with these digests (`None` for a line without one) and returns each
/// scene's result key and the paths it hashes.
fn profile_keys(
    w: &World,
    checks: &Checks,
    digests: [Option<&str>; 2],
) -> HashMap<String, (InputHash, Vec<String>)> {
    let lines: Vec<String> = ["ui:scene-a", "ui:scene-b"]
        .iter()
        .zip(digests)
        .map(|(check, digest)| match digest {
            Some(digest) => format!(r#"{{"check": "{check}", "digest": "{digest}"}}"#),
            None => format!(r#"{{"check": "{check}"}}"#),
        })
        .collect();
    *w.launcher.listing.lock().unwrap() = lines.join("\n");
    let tree = checks
        .open(&w.ctx, &TreeId::new("tree-01").unwrap())
        .unwrap()
        .1;
    let mut probe = CheckRun::default();
    let prepared = checks.prepare(&w.ctx, &tree, &["ui"], &options(false), &mut probe);
    assert_eq!(prepared.len(), 1, "{probe:?}");
    prepared[0]
        .keyed
        .iter()
        .map(|keyed| {
            let paths = keyed.inputs.iter().map(|(p, _)| p.clone()).collect();
            (
                keyed.listed.check.to_string(),
                (keyed.key.hash.clone(), paths),
            )
        })
        .collect()
}

fn edit(w: &World, path: &str, c: char) {
    let oid = Oid::new(c.to_string().repeat(40)).unwrap();
    w.git.set_object(path, oid.clone());
    // The directory's tree ID changes with any file in it.
    w.git.set_object("data/client", oid);
}

/// A client build embeds every scene's profile, so each check inherited the whole profile
/// directory from it and one profile edit changed every scene's key. A check with a digest
/// now hashes the inherited directory without the files its digest covers, while the build
/// and the listing still cover them.
#[test]
fn a_digest_input_edit_changes_only_the_key_of_the_check_whose_digest_changed() {
    let (w, checks) = profile_world(PROFILE_MANIFEST);
    let before = profile_keys(&w, &checks, [Some("a1"), Some("b1")]);
    assert_eq!(
        before["ui:scene-a"].1,
        ["data/client/layout.toml", "src"],
        "the directory is hashed by its uncovered file"
    );
    let listing_keys = w.hub.listing_keys().len();
    let listers = w.launcher.commands("lister").len();
    // The listing and the build still read the profiles.
    let product = &checks.settings.manifest.products["client"];
    assert_eq!(
        product.inputs,
        [InputPattern::from("data/client/**".to_owned())]
    );

    edit(&w, "data/client/a.json", 'a');
    let after = profile_keys(&w, &checks, [Some("a2"), Some("b1")]);
    assert_eq!(
        w.launcher.commands("lister").len(),
        listers + 1,
        "listed again"
    );
    assert!(
        w.hub.listing_keys().len() > listing_keys,
        "under a new listing key"
    );
    assert_ne!(after["ui:scene-a"].0, before["ui:scene-a"].0);
    assert_eq!(after["ui:scene-b"].0, before["ui:scene-b"].0, "reused");

    edit(&w, "data/client/layout.toml", 'b');
    let sibling = profile_keys(&w, &checks, [Some("a2"), Some("b1")]);
    assert_ne!(sibling["ui:scene-a"].0, after["ui:scene-a"].0);
    assert_ne!(sibling["ui:scene-b"].0, after["ui:scene-b"].0);
}

/// A check without a digest, or a family that names a digest input among its own inputs,
/// still hashes the file whole.
#[test]
fn explicit_inputs_and_checks_without_a_digest_still_hash_digest_inputs() {
    let (w, checks) = profile_world(PROFILE_MANIFEST);
    let before = profile_keys(&w, &checks, [Some("a1"), None]);
    assert_eq!(before["ui:scene-b"].1, ["data/client", "src"]);
    edit(&w, "data/client/a.json", 'a');
    let after = profile_keys(&w, &checks, [Some("a1"), None]);
    assert_eq!(after["ui:scene-a"].0, before["ui:scene-a"].0);
    assert_ne!(after["ui:scene-b"].0, before["ui:scene-b"].0, "no digest");

    let manifest = PROFILE_MANIFEST.replace(
        "inputs = [\"src\"]",
        "inputs = [\"src\", \"data/client/a.json\"]",
    );
    let (w, checks) = profile_world(&manifest);
    let before = profile_keys(&w, &checks, [Some("a1"), Some("b1")]);
    edit(&w, "data/client/a.json", 'a');
    let after = profile_keys(&w, &checks, [Some("a1"), Some("b1")]);
    assert_ne!(
        after["ui:scene-b"].0, before["ui:scene-b"].0,
        "an explicit family input"
    );
}

/// A build of one workspace package, `core`, and a family whose digests come from that build,
/// naming it by the same crate pattern as the product.
const CRATE_MANIFEST: &str = r#"
[product.engine]
build = "cargo build"
dir = "rust"
inputs = ["crate-lib:core"]
outputs = ["rust/target"]

[family.ui]
kind = "regression"
adapter = "jsonl"
platforms = "any"
needs = ["engine"]
digest_inputs = ["crate-lib:core"]
list = "lister"
run = "runner {checks}"
inputs = ["src"]
"#;

const CRATE_FILES: [&str; 6] = [
    "src/a.py",
    "rust/Cargo.toml",
    "rust/Cargo.lock",
    "rust/crates/core/Cargo.toml",
    "rust/crates/core/src/lib.rs",
    "rust/crates/core/tests/it.rs",
];

/// A world on [`CRATE_MANIFEST`] whose tree tracks [`CRATE_FILES`] and holds `core` in its
/// crate graph, with each file and directory at object `0…`, and a daemon on it.
fn crate_world() -> (World, Arc<Checks>) {
    let w = world(CRATE_MANIFEST, &[], FakeHistory::default());
    let dirs = [
        "src",
        "rust/crates/core",
        "rust/crates/core/src",
        "rust/crates/core/tests",
    ];
    for path in CRATE_FILES.iter().copied().chain(dirs) {
        w.git.set_object(path, Oid::new("0".repeat(40)).unwrap());
    }
    let mut trees = FakeTrees::new(&w.dir, &[]);
    trees.tracked = CRATE_FILES.map(str::to_owned).to_vec();
    let metadata = r#"{"packages": [{"name": "core",
        "manifest_path": "/repo/rust/crates/core/Cargo.toml", "dependencies": []}],
        "workspace_root": "/repo/rust"}"#;
    trees.graph.add_workspace(metadata, "/repo").unwrap();
    let checks = daemon(&w, ignite_store::local::open_in_memory().unwrap(), trees);
    (w, checks)
}

/// The `script` family had to name `engine/**` as its digest inputs, a directory that also holds
/// packages its build never reads, because a crate pattern there covered nothing: a check with a
/// digest still inherited every package of the build. A crate pattern now covers the paths it
/// resolves to, so such a check hashes none of them and keeps its key across a code edit.
#[test]
fn a_crate_digest_input_covers_the_packages_it_names() {
    let (w, checks) = crate_world();
    let before = profile_keys(&w, &checks, [Some("a1"), None]);
    assert_eq!(before["ui:scene-a"].1, ["src"], "no package path is hashed");
    assert_eq!(
        before["ui:scene-b"].1,
        [
            "rust/Cargo.lock",
            "rust/Cargo.toml",
            "rust/crates/core/Cargo.toml",
            "rust/crates/core/src",
            "src"
        ],
        "a check without a digest hashes the build's inputs whole"
    );

    let edited = Oid::new("a".repeat(40)).unwrap();
    w.git
        .set_object("rust/crates/core/src/lib.rs", edited.clone());
    w.git.set_object("rust/crates/core/src", edited);
    let after = profile_keys(&w, &checks, [Some("a1"), None]);
    assert_eq!(after["ui:scene-a"].0, before["ui:scene-a"].0, "reused");
    assert_ne!(after["ui:scene-b"].0, before["ui:scene-b"].0, "no digest");
}
