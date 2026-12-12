//! Which packages of each `nextest` family could hold the tests `ignite test <names>` names, found
//! from the files of the tree that hold each name, before anything is listed or built (see
//! "ignite test" in `docs/ignite.md`).
//!
//! A Rust test is a function, so the file that defines it holds its name, and the test belongs to
//! the package whose directory holds that file. A family whose packages hold no such file cannot
//! hold the test, and a family that lists by package (`{packages}` in its `list`) need list only
//! the packages that do. Without this, a machine that had never listed the families listed each
//! of them whole to find five of Ignite's own tests: in a cloud container on 2026-12-11,
//! `ignite test` built the client's tests (917 s), the game's Rust tests (611 s) and the client
//! (244 s) before it ran the five tests, which took 2 s.

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::manifest::{Adapter, Family};

use super::{Checks, OpenTree};

/// The last part of `word` when it can only name a Rust test, or a `::` path to one: the text
/// that the file defining the test holds. `None` for any other word, such as a recording's name,
/// which may name a check made from data.
pub(super) fn test_name_tail(word: &str) -> Option<&str> {
    let path = word.strip_suffix("::").unwrap_or(word);
    let identifier = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    if !path.split("::").all(identifier) {
        return None;
    }
    path.rsplit("::").next()
}

/// The packages of the tree that hold a file whose path or text holds some word's
/// [`test_name_tail`]. `None` when a word is not shaped like a test name, or git cannot search
/// the tree, so nothing can be said.
pub(super) fn packages_naming(tree: &OpenTree, words: &[&str]) -> Option<BTreeSet<String>> {
    let mut files: BTreeSet<String> = BTreeSet::new();
    for word in words {
        let tail = test_name_tail(word)?;
        files.extend(ignite_git::tracked::mentioning(&tree.path, tail).ok()?);
        // An integration test's binary is named after its file, which need not hold the name.
        files.extend(tree.tracked.iter().filter(|p| p.contains(tail)).cloned());
    }
    let packages = &tree.graph.packages;
    Some(
        files
            .iter()
            .filter_map(|file| {
                packages
                    .iter()
                    .filter(|p| within(file, &p.dir))
                    .max_by_key(|p| p.dir.len())
                    .map(|p| p.name.clone())
            })
            .collect(),
    )
}

/// For each `nextest` family of `all`, the packages it lists that are among `naming`: empty when
/// the family cannot hold a test the words name.
///
/// A family lists only the members of the workspace its products build in, though its crate
/// closure also holds the packages of other workspaces that those members depend on by path.
/// Counting those made `ignite test` of a name found in one of the game's card crates ask the
/// client's test build for `-p` that card crate, which the client depends on by path. Cargo
/// refused it as no member of the client's workspace, so the client tests asked for never ran.
pub(super) fn family_packages(
    checks: &Checks,
    tree: &OpenTree,
    all: &[(&str, &Family)],
    naming: &BTreeSet<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    all.iter()
        .filter(|(_, family)| family.adapter == Adapter::Nextest)
        .map(|&(name, family)| {
            let patterns = checks.listing_patterns(family);
            let mut lists: BTreeSet<String> = checks
                .closure_packages(family, &patterns, &tree.graph)
                .into_iter()
                .collect();
            if let Some(selected) = family.list.as_deref().and_then(selected_packages) {
                lists.retain(|p| selected.contains(p));
            }
            let workspaces = product_dirs(checks, family);
            if !workspaces.is_empty() {
                lists.retain(|name| {
                    tree.graph
                        .packages
                        .iter()
                        .any(|p| p.name == *name && workspaces.contains(&p.workspace))
                });
            }
            let held = lists.intersection(naming).cloned().collect();
            (name.to_owned(), held)
        })
        .collect()
}

/// The directories the products that listing `family` needs are built in: the workspaces whose
/// members its `list` can select. Empty when no such product names a directory.
fn product_dirs(checks: &Checks, family: &Family) -> BTreeSet<String> {
    let products = &checks.settings.manifest.products;
    family
        .list_needs
        .as_ref()
        .unwrap_or(&family.needs)
        .iter()
        .filter_map(|name| products.get(name)?.dir.clone())
        .collect()
}

/// The packages a `cargo nextest list` command selects with `-p` or `--package`, or `None` when
/// it selects none that way (it lists `{packages}`, the workspace, or the default members).
fn selected_packages(list: &str) -> Option<BTreeSet<String>> {
    let mut words = list.split_whitespace();
    let mut selected = BTreeSet::new();
    while let Some(word) = words.next() {
        match word {
            "{packages}" | "--workspace" | "--all" => return None,
            "-p" | "--package" => selected.extend(words.next().map(str::to_owned)),
            _ => {
                if let Some(package) = word.strip_prefix("--package=") {
                    selected.insert(package.to_owned());
                }
            }
        }
    }
    (!selected.is_empty()).then_some(selected)
}

/// Whether `path` is `dir` or lies below it; every path lies in the checkout's root, `""`.
fn within(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || path == dir
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nextest_list_command_selects_its_named_packages() {
        let some = selected_packages("cargo nextest list --locked -p a --package b --package=c");
        assert_eq!(
            some,
            Some(["a", "b", "c"].map(str::to_owned).into_iter().collect())
        );
        assert_eq!(selected_packages("cargo nextest list --workspace"), None);
        assert_eq!(selected_packages("cargo nextest list {packages}"), None);
        assert_eq!(selected_packages("cargo nextest list"), None);
    }
}
