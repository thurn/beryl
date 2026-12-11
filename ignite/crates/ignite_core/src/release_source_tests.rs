use std::collections::BTreeSet;
use std::path::Path;

use super::*;

const AT: Source<'static> = Source {
    source: "ignite",
    checks: "ignite/checks",
};

#[test]
fn the_workspace_files_and_the_released_crates_are_released_source() {
    for path in [
        "ignite/Cargo.toml",
        "ignite/Cargo.lock",
        "ignite/AGENTS.md",
        "ignite/crates/ignite_daemon/src/lib.rs",
        "ignite/crates/ignite_cli/Cargo.toml",
        "ignite/crates/ignite_hub/static/cirrus.js",
    ] {
        assert!(ignite_change(AT, path), "{path}");
    }
}

/// Neither the check manifests nor a crate the release build never compiles reaches the
/// executable, and nothing outside Ignite's source directory does.
#[test]
fn manifests_other_crates_and_other_directories_are_not() {
    for path in [
        "ignite/checks/client.toml",
        "ignite/crates/ignite_sim/src/sim.rs",
        "ignite/crates/ignite_sim/Cargo.toml",
        "ignite/sim/baseline.toml",
        "ignite/crates/README.md",
        "ignite.toml",
        "docs/ignite.md",
        "ignited/crates/ignite_core/src/lib.rs",
    ] {
        assert!(!ignite_change(AT, path), "{path}");
    }
    // Manifests configured inside a released crate are still excluded.
    let nested = Source::ignite("ignite/crates/ignite_core/checks");
    assert!(!ignite_change(
        nested,
        "ignite/crates/ignite_core/checks/a.toml"
    ));
    assert!(ignite_change(nested, "ignite/crates/ignite_core/src/a.rs"));
}

/// The workspace crates a package's manifest names as dependencies, by their directory names.
fn workspace_dependencies(crates: &Path, name: &str) -> BTreeSet<String> {
    let text = std::fs::read_to_string(crates.join(name).join("Cargo.toml")).unwrap();
    let manifest: toml::Table = text.parse().unwrap();
    ["dependencies", "build-dependencies"]
        .iter()
        .filter_map(|section| manifest.get(*section)?.as_table())
        .flat_map(|table| table.keys())
        .filter(|dependency| crates.join(dependency).join("Cargo.toml").is_file())
        .cloned()
        .collect()
}

/// [`RELEASED_CRATES`] is exactly the executable's package and the workspace crates it depends
/// on, directly or not, outside test-only dependencies. A crate missing from the list would let
/// a change to the executable land without needing the release capability.
#[test]
fn the_released_crates_are_the_executables_dependencies() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = BTreeSet::new();
    let mut queue = vec![RELEASED_CRATES[0].to_owned()];
    while let Some(name) = queue.pop() {
        if found.insert(name.clone()) {
            queue.extend(workspace_dependencies(crates, &name));
        }
    }
    let listed: BTreeSet<String> = RELEASED_CRATES.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(found, listed);
}
