//! Cargo's package arguments for a build, and the comparison of a subset's features with the
//! whole workspace's (see the parent module's documentation).

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::ids::{InputHash, TreeId};

use super::{BuildManager, PACKAGES};

/// What a whole-workspace feature tree depends on: the workspace's directory, the state of its
/// Cargo files and the packages the product leaves out of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct WholeKey {
    pub(super) dir: String,
    pub(super) cargo_state: InputHash,
    pub(super) exclude: Vec<String>,
}

/// Cargo's arguments selecting `packages`, or the whole workspace less `exclude` when none are
/// named.
pub(super) fn package_args(packages: &[String], exclude: &[String]) -> Vec<String> {
    if packages.is_empty() {
        let mut args = vec!["--workspace".to_owned()];
        args.extend(
            exclude
                .iter()
                .flat_map(|p| ["--exclude".to_owned(), p.clone()]),
        );
        return args;
    }
    packages
        .iter()
        .flat_map(|p| ["-p".to_owned(), p.clone()])
        .collect()
}

/// The build command split at whitespace, with `{packages}` replaced by Cargo's package
/// arguments. The command runs directly, not through a shell.
pub(crate) fn command(build: &str, packages: &[String], exclude: &[String]) -> Vec<String> {
    build
        .split_whitespace()
        .flat_map(|word| {
            if word == PACKAGES {
                package_args(packages, exclude)
            } else {
                vec![word.to_owned()]
            }
        })
        .collect()
}

/// Each package in `cargo tree -e features --format '{p}|{f}'` output with the feature sets it
/// is built with, keyed by [`package_key`]. A package can appear with more than one set, for
/// example once as a build dependency and once as a normal one. Lines without `|` are feature
/// nodes and are skipped.
fn feature_sets(text: &str) -> BTreeMap<&str, BTreeSet<&str>> {
    let mut sets: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for line in text.lines() {
        let Some((package, features)) = line.split_once('|') else {
            continue;
        };
        let features = features.trim_end().trim_end_matches("(*)").trim_end();
        sets.entry(package_key(package.trim()))
            .or_default()
            .insert(features);
    }
    sets
}

/// A package of `cargo tree`'s `{p}` without the directory of a local package: `name v1.0.0
/// (/trees/tree-02/engine/crates/name)` becomes `name v1.0.0`, while a git source such as
/// `(https://github.com/o/r#c8d6e3ef)` stays. The whole workspace's feature tree is computed once
/// per state of the Cargo files and shared by every tree, and a local package's directory names
/// the tree it was computed in. With the directory kept, every workspace package of any other
/// tree compared as different, so each `ignite test` there built and listed the whole
/// workspace's test binaries rather than its tests' packages: after a one-line change to
/// `vellum_rules`, 45 crates and 72 to 143 CPU seconds where the package alone took 14.
fn package_key(package: &str) -> &str {
    let Some(start) = package.rfind(" (") else {
        return package;
    };
    let Some(source) = package[start + 2..].strip_suffix(')') else {
        return package;
    };
    let windows_drive = source.as_bytes().get(1) == Some(&b':');
    if source.starts_with('/') || source.starts_with('\\') || windows_drive {
        &package[..start]
    } else {
        package
    }
}

/// The names of the crates whose features in the subset's tree differ from the whole
/// workspace's, sorted.
pub(super) fn feature_differences(whole: &str, subset: &str) -> Vec<String> {
    let whole = feature_sets(whole);
    let mut differing: BTreeSet<String> = BTreeSet::new();
    for (package, sets) in feature_sets(subset) {
        if whole.get(package) != Some(&sets) {
            let name = package.split_whitespace().next().unwrap_or(package);
            differing.insert(name.to_owned());
        }
    }
    differing.into_iter().collect()
}

impl BuildManager {
    /// [`ignite_core::traits::Builds::selected`]: `packages`, or none when the product's build
    /// would build the whole workspace for them because their features differ from the whole
    /// workspace's, or when that cannot be told. A product whose build says no `{packages}`
    /// builds the same thing for any caller, so `packages` are what the caller selects.
    pub(super) fn selected_packages(
        &self,
        tree: &TreeId,
        product: &str,
        packages: &[String],
    ) -> Vec<String> {
        let Ok(plan) = self.plan(tree, product, packages) else {
            return Vec::new();
        };
        if plan.request.packages.is_empty() {
            return packages.to_vec();
        }
        match self.differing_features(&plan) {
            Ok(differing) if differing.is_empty() => plan.request.packages,
            _ => Vec::new(),
        }
    }
}
