//! Reusing a `nextest` family's newest listing for the packages whose test names cannot have
//! changed (see "Kept listings" in `docs/ignite.md`).
//!
//! A `nextest` family's listing hash covers every package of its workspace, so a change to one
//! card file missed the kept listing of the game's test family, and listing it again built
//! every test binary of the workspace: 405 s and 97 crates for a one-line change. Yet a
//! package's test names are fixed by the package's own files (its manifest among them), what
//! its build script and `include_str!` read (its observed reads), the manifests of the members
//! that depend on it, directly or through other members (they can enable its features, and so
//! its `#[cfg(feature = ...)]` tests), the workspace's root manifest, the toolchain, Cargo and
//! nextest configuration, and the family's commands. No package here gets tests from another
//! package's code: the repository has no procedural macros and no exported macro that writes a
//! test. So neither the lock file nor the manifest of a member that does not depend on the
//! package can change its test names: one member's new dependency used to mark every package
//! of the workspace as changed, and listing the client's tests then built 42 crates in 357 s.
//! A lock file change still reruns the checks themselves, whose inputs hold it.
//!
//! So a `nextest` listing also keeps one hash per package over exactly those inputs. When a
//! tree misses the kept listing, the family's newest listing is compared package by package:
//! with no package changed it serves as it is and nothing is built; otherwise a family whose
//! `list` says `{packages}` is listed for the changed packages alone, and their tests replace
//! theirs in the newest listing. A family that cannot be listed for some packages is listed
//! whole, as before.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ignite_core::ids::{InputHash, Oid};
use ignite_core::inputs::{self, CrateGraph, Package};
use ignite_core::manifest::{Adapter, Family, InputPattern};
use ignite_core::protocol::hub::ListingKey;

use super::listings::{Kept, Listing, Origin};
use super::observed;
use super::{Checks, OpenTree};
use crate::server::Context;

/// What a `nextest` family's newest listing still says for the tree at hand.
#[derive(Debug)]
pub(crate) enum Reuse {
    /// No package's test names can have changed: the newest listing serves as it is.
    Whole(Kept),
    /// The packages in `changed` must be listed again; `base` holds every other package's.
    Partial { base: Kept, changed: Vec<String> },
}

impl Checks {
    /// How much of the newest listing of `name` the tree can reuse, or `None` when it must be
    /// listed whole: the family is not a `nextest` family this machine runs, it has no newest
    /// listing with package hashes, or a package changed and the family cannot be listed for
    /// some packages only.
    pub(crate) fn reuse(
        &self,
        ctx: &Context,
        tree: &OpenTree,
        name: &str,
        family: &Family,
    ) -> Option<Reuse> {
        if family.adapter != Adapter::Nextest || !self.families().any(|(own, _)| own == name) {
            return None;
        }
        let base = self.latest_listing(name)?;
        let old = base.packages.clone()?;
        if base.checks.iter().any(|c| c.package.is_none()) {
            return None;
        }
        let now = self.package_hashes(ctx, tree, family, &base)?;
        let changed: BTreeSet<String> = now
            .keys()
            .chain(old.keys())
            .filter(|p| now.get(*p) != old.get(*p))
            .cloned()
            .collect();
        if changed.is_empty() {
            return Some(Reuse::Whole(Kept {
                packages: Some(now),
                ..base
            }));
        }
        if !Self::lists_packages(family) {
            return None;
        }
        // A package that is gone needs no listing: its tests leave with it.
        let changed = changed
            .into_iter()
            .filter(|p| now.contains_key(p))
            .collect();
        Some(Reuse::Partial { base, changed })
    }

    /// The listing made from `base` and a fresh listing of the `changed` packages: `base`'s
    /// tests of every other package, then the fresh tests, with the fresh observed reads of the
    /// changed packages. A fresh listing of the whole family is returned as it is.
    pub(crate) fn merged(
        base: Kept,
        changed: &[String],
        fresh: Listing,
        key: Option<ListingKey>,
    ) -> Listing {
        if !matches!(fresh.origin, Origin::Scoped) {
            return fresh;
        }
        // A package the fresh listing holds tests of is taken from it, even one that did not
        // change, so no test is listed twice.
        let mut changed: BTreeSet<String> = changed.iter().cloned().collect();
        changed.extend(fresh.checks.iter().filter_map(|c| c.package.clone()));
        let is_changed = |package: Option<&String>| package.is_some_and(|p| changed.contains(p));
        let mut checks: Vec<_> = base
            .checks
            .into_iter()
            .filter(|c| !is_changed(c.package.as_ref()))
            .collect();
        checks.extend(fresh.checks);
        let mut reads = base.reads.unwrap_or_default();
        reads.retain(|p, _| !changed.contains(p.as_str()));
        for (package, paths) in fresh.reads.unwrap_or_default() {
            if changed.contains(package.as_str()) {
                reads.insert(package, paths);
            }
        }
        Listing {
            checks,
            origin: Origin::Made { key },
            reads: Some(reads),
        }
    }

    /// The hash of what can change each package's test names, for every package whose tests
    /// `listing` may hold (see the module's header). `None` when the tree cannot be read, or a
    /// test of `listing` belongs to no package the hash can cover.
    pub(crate) fn package_hashes(
        &self,
        ctx: &Context,
        tree: &OpenTree,
        family: &Family,
        listing: &Kept,
    ) -> Option<BTreeMap<String, InputHash>> {
        let packages = self.listed_packages(tree, family, listing);
        // A test of a package the crate graph does not hold, or that the family's commands
        // leave out, has no inputs this hash can name.
        let unknown = listing
            .checks
            .iter()
            .any(|c| c.package.as_ref().is_none_or(|p| !packages.contains(p)));
        if unknown {
            return None;
        }
        if family.listing_uses_compile_inputs && listing.reads.is_none() {
            return None;
        }
        let reads = listing
            .reads
            .as_ref()
            .map(|reads| observed::tracked_only(reads, &tree.tracked))
            .unwrap_or_default();
        let shared = Self::shared_paths(tree, family, &packages);
        let mut own: Vec<(String, Vec<String>)> = Vec::new();
        for package in &packages {
            let Some(found) = tree.graph.packages.iter().find(|p| p.name == *package) else {
                continue;
            };
            let mut paths = shared.clone();
            paths.push(found.dir.clone());
            paths.extend(
                Self::dependent_manifests(&tree.graph, found)
                    .into_iter()
                    .filter(|p| tree.tracked.contains(p)),
            );
            paths.extend(reads.get(package).into_iter().flatten().cloned());
            if !family.listing_uses_compile_inputs {
                let extra = family.package_patterns(Some(package));
                paths.extend(
                    inputs::resolve(extra, Some(package), &tree.graph, &tree.tracked).ok()?,
                );
            }
            paths.sort();
            paths.dedup();
            own.push((package.clone(), paths));
        }
        let mut every: Vec<String> = own.iter().flat_map(|(_, p)| p.iter().cloned()).collect();
        every.sort();
        every.dedup();
        let ids = inputs::object_ids(ctx.git.as_ref(), &tree.path, &every).ok()?;
        let ids: HashMap<String, Oid> = Self::listing_ids(ctx, tree, family, ids)
            .into_iter()
            .collect();
        Some(
            own.into_iter()
                .map(|(package, paths)| {
                    let found: Vec<(String, Oid)> = paths
                        .into_iter()
                        .filter_map(|p| ids.get(&p).map(|oid| (p, oid.clone())))
                        .collect();
                    (package, self.listing_hash(family, &found))
                })
                .collect(),
        )
    }

    /// The packages whose tests a `nextest` family's listing can hold: the packages of the
    /// workspaces its listed tests belong to, less those its whole-workspace command leaves
    /// out, and only those its `list` names with `-p` when it names any.
    fn listed_packages(&self, tree: &OpenTree, family: &Family, listing: &Kept) -> Vec<String> {
        let graph = &tree.graph;
        let holding: BTreeSet<&str> = listing
            .checks
            .iter()
            .filter_map(|c| c.package.as_deref())
            .filter_map(|p| graph.packages.iter().find(|found| found.name == p))
            .map(|p| p.workspace.as_str())
            .collect();
        let named = named_packages(family.list.as_deref().unwrap_or_default());
        let exclude = self.nextest_exclude(family);
        graph
            .packages
            .iter()
            .filter(|p| holding.contains(p.workspace.as_str()))
            .filter(|p| named.is_empty() || named.contains(&p.name))
            .filter(|p| !exclude.contains(&p.name))
            .map(|p| p.name.clone())
            .collect()
    }

    /// The manifests of `package` and of every member of its workspace that depends on it,
    /// directly or through other members, development dependencies included: each can enable
    /// features of `package`, and so change which of its tests exist.
    fn dependent_manifests(graph: &CrateGraph, package: &Package) -> Vec<String> {
        let members: Vec<&Package> = graph
            .packages
            .iter()
            .filter(|p| p.workspace == package.workspace)
            .collect();
        let mut found: BTreeSet<&str> = BTreeSet::from([package.dir.as_str()]);
        let mut queue = vec![package.dir.as_str()];
        while let Some(dir) = queue.pop() {
            for member in &members {
                if member.dep_dirs.iter().any(|d| d == dir) && found.insert(&member.dir) {
                    queue.push(&member.dir);
                }
            }
        }
        found
            .into_iter()
            .map(|dir| join(dir, "Cargo.toml"))
            .collect()
    }

    /// The paths every package's hash covers: each root manifest, toolchain file, Cargo
    /// configuration and nextest configuration of the workspaces holding `packages` (in each
    /// workspace's home directory and at its root, where nextest reads its configuration, and at
    /// the repository root). By default, also the declared paths that its listing may read.
    /// Neither the lock file nor another member's manifest is among them: see the module's
    /// header.
    fn shared_paths(tree: &OpenTree, family: &Family, packages: &[String]) -> Vec<String> {
        let graph = &tree.graph;
        let holding = || graph.packages.iter().filter(|p| packages.contains(&p.name));
        let workspaces: BTreeSet<&str> = holding().map(|p| p.workspace.as_str()).collect();
        let roots: BTreeSet<&str> = holding().map(|p| p.root.as_str()).collect();
        let mut paths: Vec<String> = Vec::new();
        for workspace in workspaces.into_iter().chain(roots) {
            for name in [
                "Cargo.toml",
                "rust-toolchain.toml",
                "rust-toolchain",
                ".cargo/config.toml",
                ".cargo/config",
                ".config/nextest.toml",
            ] {
                paths.push(join(workspace, name));
            }
        }
        for name in [
            "rust-toolchain.toml",
            "rust-toolchain",
            ".cargo/config.toml",
            ".cargo/config",
            ".config/nextest.toml",
        ] {
            paths.push(name.to_owned());
        }
        paths.retain(|p| tree.tracked.contains(p));
        if !family.listing_uses_compile_inputs {
            let declared: Vec<InputPattern> = family
                .inputs
                .iter()
                .filter(|p| matches!(p, InputPattern::Path(_)))
                .cloned()
                .collect();
            if let Ok(more) = inputs::resolve(&declared, None, graph, &tree.tracked) {
                paths.extend(more);
            }
        }
        paths.sort();
        paths.dedup();
        paths
    }
}

/// The packages a command names with `-p <package>` or `--package <package>`.
fn named_packages(command: &str) -> Vec<String> {
    let words: Vec<&str> = command.split_whitespace().collect();
    words
        .windows(2)
        .filter(|w| w[0] == "-p" || w[0] == "--package")
        .map(|w| w[1].to_owned())
        .collect()
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}
