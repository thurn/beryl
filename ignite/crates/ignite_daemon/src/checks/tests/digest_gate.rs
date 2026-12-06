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
