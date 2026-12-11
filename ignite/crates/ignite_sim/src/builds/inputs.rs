//! What each build product and check family reads, from the snapshot's manifests, and whether a
//! landing's files touch it. Matching is `ignite_core::inputs::ChangedPaths`, the index the
//! landing gate and tip verification use (`docs/ignite.md`, "Input hashes").
//!
//! Assumptions:
//!
//! - **The manifests in force** are those recorded at the window's end (`moment = "to"`), or at
//!   the warm-up's start when the snapshot holds no others. The snapshot holds only those two
//!   moments, and the end's manifests name every family and product the window's history ran.
//!   Each `.toml` file is parsed with the others; a file that does not parse on its own (such as
//!   a configuration file with no `[family.*]` or `[product.*]` table that the strict parse
//!   refuses) is left out.
//! - **Crate patterns.** The snapshot holds no crate graph, so `crate:<p>` and `crate-lib:<p>`
//!   are taken to read every path below a directory named `<p>` and every workspace's lock file
//!   and toolchain file. That is the layout `cargo new` makes and that a package's dependents
//!   are not counted: a landing that changes only a dependency of `<p>` does not touch it. The
//!   error is towards fewer rebuilds and more cache hits. `crate-closure` reads every Rust
//!   source, `Cargo.toml`, lock file and toolchain file, since it stands for every package.
//! - **A family's inputs** are its `inputs`, every package's `package_inputs`, its
//!   `digest_inputs` and the inputs of the products it `needs`, as a check's input hash takes
//!   them. Inputs a check's own `list` line names are not in the manifests and are not modelled.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ignite_core::inputs::ChangedPaths;
use ignite_core::manifest::{InputPattern, Manifest};

use crate::snapshot::Snapshot;

/// The files every Cargo build reads beside its packages' directories.
const WORKSPACE_FILES: [&str; 3] = [
    "**/Cargo.lock",
    "**/rust-toolchain.toml",
    "**/rust-toolchain",
];

/// The inputs of each product and family, by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inputs {
    pub products: BTreeMap<String, Vec<InputPattern>>,
    pub families: BTreeMap<String, Vec<InputPattern>>,
}

impl Inputs {
    /// The inputs of the manifests in force in `snapshot`.
    pub fn from_snapshot(snapshot: &Snapshot) -> Self {
        Self::from_manifest(&manifest_in_force(snapshot))
    }

    pub fn from_manifest(manifest: &Manifest) -> Self {
        let products: BTreeMap<String, Vec<InputPattern>> = manifest
            .products
            .iter()
            .map(|(name, p)| (name.clone(), p.inputs.clone()))
            .collect();
        let families = manifest
            .families
            .iter()
            .map(|(name, declared)| {
                let f = &declared.family;
                let mut patterns = f.inputs.clone();
                patterns.extend(f.package_inputs.values().flatten().cloned());
                patterns.extend(f.digest_inputs.iter().cloned());
                for product in &f.needs {
                    patterns.extend(products.get(product).into_iter().flatten().cloned());
                }
                (name.clone(), patterns)
            })
            .collect();
        Inputs { products, families }
    }

    /// Whether `changed` touches an input of `product`. An unknown product is touched by every
    /// change, so it is never wrongly kept.
    pub fn product_touched(&self, product: &str, changed: &ChangedPaths) -> bool {
        self.products
            .get(product)
            .is_none_or(|patterns| touches(patterns, changed))
    }

    /// Whether `changed` touches an input of `family`. An unknown family is touched by every
    /// change.
    pub fn family_touched(&self, family: &str, changed: &ChangedPaths) -> bool {
        self.families
            .get(family)
            .is_none_or(|patterns| touches(patterns, changed))
    }
}

/// The manifests in force, as the module header says. Used by the simulator's gate and tip
/// parts, which read each family's `always`, `builds` and `needs`.
pub fn manifest_in_force(snapshot: &Snapshot) -> Manifest {
    let moment = if snapshot.manifests.iter().any(|m| m.moment == "to") {
        "to"
    } else {
        "warmup"
    };
    let files: Vec<(PathBuf, String)> = snapshot
        .manifests
        .iter()
        .filter(|m| {
            m.moment == moment
                && Path::new(&m.path)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
        })
        .map(|m| (PathBuf::from(&m.path), m.text.clone()))
        .collect();
    parse(&files)
}

/// Parses the manifest files together, leaving out any file that does not parse alone.
fn parse(files: &[(PathBuf, String)]) -> Manifest {
    if let Ok(manifest) = Manifest::from_files(files) {
        return manifest;
    }
    let usable: Vec<(PathBuf, String)> = files
        .iter()
        .filter(|file| Manifest::from_files(std::slice::from_ref(*file)).is_ok())
        .cloned()
        .collect();
    Manifest::from_files(&usable).unwrap_or_default()
}

/// Whether `changed` touches any of `patterns`, with crate patterns as the module header says.
pub fn touches(patterns: &[InputPattern], changed: &ChangedPaths) -> bool {
    if changed.is_empty() {
        return false;
    }
    let workspace = || WORKSPACE_FILES.iter().any(|p| changed.any_matches(p));
    patterns.iter().any(|pattern| match pattern {
        InputPattern::Path(path) => changed.any_matches(path),
        InputPattern::Crate(package) | InputPattern::CrateLib(package) => {
            changed.any_matches(&format!("**/{package}")) || workspace()
        }
        InputPattern::CrateClosure => {
            changed.any_matches("**/*.rs") || changed.any_matches("**/Cargo.toml") || workspace()
        }
    })
}
