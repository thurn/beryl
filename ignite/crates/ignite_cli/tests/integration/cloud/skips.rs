//! A cloud session's `check` and `land` use the `[pool.cloud] skips` that are current on
//! `repository.staging`, even when the session's tree (for example one resumed from an older saved
//! commit) and `repository.green` have an `ignite.toml` that lacks that skip.

use super::*;

fn config_with_green(url: &str, skips: &str) -> String {
    format!(
        r#"[repository]
remote = "origin"
staging = "staging"
master = "master"
green = "refs/ignite/green"
trees = ".trees"
checks = "checks"
saved = "refs/ignite/tickets/"

[hub]
url = "{url}"
project = "e2e"

[gate]
threshold = 1000000000.0
cap = 400

[pool.cloud]
launcher = "alpha"
environment = "env_test"
repository = "https://example.invalid/repo"
skips = {{ {skips} }}
launch_tier = "light"
"#
    )
}

/// `native` fails if listed, proving a cloud session never lists it once `staging` skips it.
const FAILING_NATIVE_MANIFEST: &str = r#"[family.core]
kind = "regression"
adapter = "jsonl"
platforms = "any"
always = true
list = '{adapter} list'
run = '{adapter} run {checks}'
inputs = ["crate:alpha"]

[family.native]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = 'sh -c "echo native-listed >&2; exit 1"'
run = '{adapter} run {checks}'
inputs = ["crate:alpha"]
"#;

#[test]
fn a_cloud_tree_whose_ignite_toml_lacks_a_staging_skip_still_skips_that_family() {
    let cloud = Cloud::new("green-skips");
    let url = {
        let toml = std::fs::read_to_string(cloud.root.join("seed/ignite.toml")).unwrap();
        toml.lines()
            .find_map(|line| {
                line.strip_prefix("url = \"")
                    .and_then(|rest| rest.strip_suffix('"'))
            })
            .unwrap()
            .to_owned()
    };

    // Replace `staging` with a commit whose `ignite.toml` has `green = "refs/ignite/green"` and
    // NO skip for `native`, and whose `native` family fails if listed.
    let work = clone(&cloud.root, &cloud.remote, "prep");
    identify(&work);
    let (_, command, _) = crate::fixture::adapter("core-checks");
    std::fs::write(work.join("ignite.toml"), config_with_green(&url, "")).unwrap();
    std::fs::write(
        work.join("checks/families.toml"),
        FAILING_NATIVE_MANIFEST.replace("{adapter}", command),
    )
    .unwrap();
    git(&work, &["commit", "-q", "-am", "chore: unskip native"]);
    git(&work, &["push", "-q", "origin", "HEAD:staging"]);

    // Reserve a ticket and save a commit on `refs/ignite/tickets/<id>` based on that older
    // `ignite.toml` (which lacks the skip for `native`).
    let (id, code) = cloud.reserved("Use staging skips on resumed work", SESSION);
    let lib = work.join("crates/alpha/src/lib.rs");
    let mut contents = std::fs::read_to_string(&lib).unwrap();
    contents.push_str("\npub fn add5(a: u32, b: u32) -> u32 {\n    add(a, b) + 5\n}\n");
    std::fs::write(&lib, contents).unwrap();
    git(&work, &["commit", "-q", "-am", "feat: add5"]);
    git(
        &work,
        &[
            "push",
            "-q",
            "origin",
            &format!("HEAD:refs/ignite/tickets/{id}"),
        ],
    );

    // Advance `staging` with a commit whose `ignite.toml` skips `native`, and leave
    // `refs/ignite/green` at the older commit without the skip, as when green lags staging. Both
    // `check` and `land` operate on a tree whose own `ignite.toml` lacks the skip.
    git(&work, &["checkout", "-q", "HEAD~1"]);
    std::fs::write(
        work.join("ignite.toml"),
        config_with_green(&url, r#"native = "runs only on the fleet""#),
    )
    .unwrap();
    git(
        &work,
        &["commit", "-q", "-am", "chore: skip native on staging"],
    );
    git(&work, &["push", "-q", "origin", "HEAD:staging"]);
    git(&work, &["push", "-q", "origin", "HEAD~1:refs/ignite/green"]);

    // Start the cloud session: it resumes the saved commit whose `ignite.toml` lacks the skip.
    let session = cloud.container("box");
    let (status, text) = session.ignite(&[
        "start",
        id.as_str(),
        "--cloud-code",
        &code,
        "--cloud-hub",
        &cloud.listener(),
    ]);
    assert_eq!(status, Some(0), "{text}");
    let tree_toml = std::fs::read_to_string(session.checkout.join("ignite.toml")).unwrap();
    assert!(
        !tree_toml.contains("runs only on the fleet"),
        "the tree's own ignite.toml should lack staging's skip:\n{tree_toml}"
    );

    // `ignite check` must skip `native` (listing `native` would exit 1).
    let (status, text) = session.ignite(&["check"]);
    assert_eq!(status, Some(0), "{text}");

    // `ignite land` must also skip `native` and record it as deferred.
    let (status, text, errors) =
        session.ignite_split(&["--json", "land", "-m", "Landed with staging skips."]);
    assert_eq!(status, Some(0), "{text}{errors}");
    let landed: serde_json::Value = serde_json::from_str(text.trim())
        .unwrap_or_else(|_| panic!("land answers with JSON: {text}{errors}"));
    assert_eq!(
        landed["deferred_families"],
        serde_json::json!(["native"]),
        "{text}"
    );
}
