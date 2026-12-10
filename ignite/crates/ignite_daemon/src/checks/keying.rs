//! Keying a family's listed checks: the paths each check's input hash covers, their git object
//! IDs from one reading of the tree, and the hash of the listing's sources (see "Input hashes"
//! in `docs/ignite.md`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use ignite_core::hash;
use ignite_core::ids::{CheckName, InputHash, Oid};
use ignite_core::inputs;
use ignite_core::manifest::{Family, InputPattern};
use ignite_core::protocol::hub::{NO_CALIBRATION_DIGEST, ResultKey};
use ignite_core::traits::{Error, Result};

use super::listings::Listing;
use super::run_reads::{self, RunReads};
use super::{Checks, Failure, Keyed, Listed, OpenTree, incomplete, invalid_entry, observed};
use crate::server::Context;

type PackagePaths<'a> = HashMap<(Option<&'a str>, bool), Arc<[String]>>;

/// Keep one allocation for each distinct input list in this pass.
pub(super) fn share_inputs<T: Eq + std::hash::Hash>(
    shared: &mut HashSet<Arc<[T]>>,
    inputs: Vec<T>,
) -> Arc<[T]> {
    if let Some(found) = shared.get(inputs.as_slice()) {
        return Arc::clone(found);
    }
    let inputs: Arc<[T]> = inputs.into();
    shared.insert(Arc::clone(&inputs));
    inputs
}

impl Checks {
    /// Keys a listing's checks, and hashes its sources, from one reading of the tree. Returns
    /// the keyed checks, the checks whose inputs cannot be resolved, and the sources hash
    /// (`None` when the tree could not be read). When `only` is `Some`, only those checks are
    /// resolved and keyed, while the sources hash still covers the whole listing.
    ///
    /// A `nextest` family's checks also hash the files each test opened at run time, as its
    /// last run at the same coarse hash recorded them (see [`run_reads`]).
    pub(super) fn key_listing(
        &self,
        ctx: &Context,
        tree: &OpenTree,
        (name, family): (&str, &Family),
        listing: &Listing,
        only: Option<&HashSet<CheckName>>,
    ) -> (Vec<Keyed>, Vec<Failure>, Option<InputHash>) {
        let mut keyed = Vec::new();
        let mut broken = Vec::new();
        // Each check's input paths first, then the object IDs of all of them from one reading
        // of the tree. Reading per check ran two git commands per check, which for the
        // thousands of checks in a round took most of an hour under load.
        let mut resolved = Vec::new();
        // Checks of one package share every family and package pattern, and matching patterns
        // against every tracked file is the costly part, so each package's base paths are
        // resolved once and any per-check `listed.inputs` are merged on top.
        let mut memo = PackagePaths::new();
        let mut path_groups = HashMap::new();
        let tracked_set: HashSet<&str> = tree.tracked.iter().map(String::as_str).collect();
        // The observed reads that are tracked in this tree: a file the build read that is gone
        // now names no path, which changes the hash.
        let reads = listing
            .reads
            .as_ref()
            .map(|reads| observed::tracked_only(reads, &tree.tracked));
        let wanted: Vec<&Listed> = listing
            .checks
            .iter()
            .filter(|listed| only.is_none_or(|set| set.contains(&listed.check)))
            .collect();
        let lists = if !wanted.is_empty() && run_reads::records(family) {
            let packages: BTreeSet<String> =
                wanted.iter().filter_map(|l| l.package.clone()).collect();
            Some(self.read_lists(ctx, tree, (name, family), &packages))
        } else {
            None
        };
        let known_paths = lists.as_ref().map(|_| observed::known_paths(&tree.tracked));
        for listed in wanted {
            if let Some(why) = &listed.refused {
                eprintln!("ignite: {why}");
                broken.push(refusal(&listed.check, why));
                continue;
            }
            match self.key_paths(
                tree,
                family,
                listed,
                reads.as_ref(),
                &tracked_set,
                &mut memo,
            ) {
                Ok(paths) => {
                    let run = lists
                        .as_ref()
                        .zip(known_paths.as_ref())
                        .map_or(RunReads::NotRecorded, |(lists, known)| {
                            run_reads::for_check(lists, listed, &paths, known)
                        });
                    let paths = match &run {
                        RunReads::Known { added, .. } if !added.is_empty() => {
                            let mut combined = paths.to_vec();
                            combined.extend(added.iter().cloned());
                            combined.sort();
                            combined.into()
                        }
                        _ => paths,
                    };
                    let next = path_groups.len();
                    let group = *path_groups.entry(paths).or_insert(next);
                    resolved.push((listed, group, run));
                }
                Err(error) => broken.push(invalid_entry(&listed.check, &error)),
            }
        }
        let mut sources = Self::source_paths(tree, &listing.checks);
        // A kept listing holds only while the files its build was observed to read are as they
        // were, since a build script may generate tests from them.
        sources.extend(reads.iter().flat_map(observed::every_path));
        sources.sort();
        sources.dedup();
        let every: BTreeSet<&String> = path_groups
            .keys()
            .flat_map(|paths| paths.iter())
            .chain(&sources)
            .collect();
        let every: Vec<String> = every.into_iter().cloned().collect();
        let ids = match inputs::object_ids(ctx.git.as_ref(), &tree.path, &every) {
            Ok(ids) => ids,
            Err(error) => {
                for (listed, _, _) in resolved {
                    broken.push(incomplete(&listed.check, &error));
                }
                return (keyed, broken, None);
            }
        };
        let ids: HashMap<String, Oid> = ids.into_iter().collect();
        let own_ids = |paths: &[String]| -> Vec<(String, Oid)> {
            let mut own: Vec<(String, Oid)> = paths
                .iter()
                .filter_map(|p| ids.get(p).map(|oid| (p.clone(), oid.clone())))
                .collect();
            own.sort();
            own
        };
        let mut shared = HashSet::new();
        let mut groups: Vec<_> = path_groups.into_iter().collect();
        groups.sort_by_key(|(_, group)| *group);
        let groups: Vec<_> = groups
            .into_iter()
            .map(|(paths, _)| share_inputs(&mut shared, own_ids(&paths)))
            .collect();
        for (listed, group, run) in resolved {
            keyed.push(self.keyed(family, listed.clone(), Arc::clone(&groups[group]), run));
        }
        // A family whose listing ignores comments compares its sources by their code alone.
        let sources = Self::sources_hash(&Self::listing_ids(ctx, tree, family, own_ids(&sources)));
        (keyed, broken, Some(sources))
    }

    /// The paths a check's input hash covers: its family's inputs, the family's
    /// `package_inputs` for the check's package, the check's own inputs and, where the listing
    /// carries observed reads, what the packages of the check's closure were observed to read.
    /// `memo` holds the base paths already resolved for a package, excluding `listed.inputs`,
    /// apart for checks with and without a digest.
    ///
    /// A check with a `digest`, in a family that declares `digest_inputs`, hashes the paths it
    /// inherits from its products without the files `digest_inputs` names: its digest already
    /// says what of those files it depends on. A client build embeds every scene's interface
    /// profile and fault allowance, so hashing those files whole made one scene's edit change
    /// the key of every scene's check, not only the one whose digest changed. Paths named by the family's own
    /// inputs, its `package_inputs` or the check's own inputs are hashed whole as before.
    fn key_paths<'a>(
        &self,
        tree: &OpenTree,
        family: &Family,
        listed: &'a Listed,
        reads: Option<&observed::Reads>,
        tracked_set: &HashSet<&str>,
        memo: &mut PackagePaths<'a>,
    ) -> Result<Arc<[String]>> {
        let digested = listed.digest.is_some() && !family.digest_inputs.is_empty();
        let memo_key = (listed.package.as_deref(), digested);
        let base = if let Some(paths) = memo.get(&memo_key) {
            Arc::clone(paths)
        } else {
            let package = listed.package.as_deref();
            let resolve = |patterns: &[InputPattern]| {
                inputs::resolve(patterns, package, &tree.graph, &tree.tracked)
                    .map_err(|e| Error::Invalid(e.to_string()))
            };
            let (mut own, inherited) = self.split_patterns(family, reads.is_some());
            own.extend_from_slice(family.package_patterns(package));
            let mut paths = if digested {
                let mut paths: BTreeSet<String> = resolve(&own)?.into_iter().collect();
                let inherited = resolve(&inherited)?;
                let covered = digest_cover(&family.digest_inputs, tree)?;
                paths.extend(inputs::uncovered(&inherited, &covered, &tree.tracked));
                inputs::outermost(paths)
            } else {
                own.extend(inherited);
                resolve(&own)?
            };
            if let (Some(reads), Some(package)) = (reads, package) {
                // A package the crate graph does not hold has no compile units of its own to read.
                let closure = inputs::closure(package, &tree.graph)
                    .unwrap_or_else(|_| vec![package.to_owned()]);
                paths.extend(observed::paths_for(reads, &closure));
                paths.sort();
                paths.dedup();
            }
            let paths: Arc<[String]> = paths.into();
            memo.insert(memo_key, Arc::clone(&paths));
            paths
        };
        if listed.inputs.is_empty() {
            return Ok(base);
        }
        let all_literal_files = listed.inputs.iter().all(|input| {
            !input.contains(['*', '?'])
                && !input.starts_with("crate:")
                && input != "crate-closure"
                && tracked_set.contains(input.trim_end_matches('/'))
        });
        if all_literal_files {
            let mut paths = None;
            for input in &listed.inputs {
                let file = input.trim_end_matches('/');
                if !paths
                    .as_deref()
                    .unwrap_or(base.as_ref())
                    .iter()
                    .any(|dir| inputs::is_within(file, dir))
                {
                    paths
                        .get_or_insert_with(|| base.to_vec())
                        .push(file.to_owned());
                }
            }
            return Ok(paths.map_or(base, |mut paths| {
                paths.sort();
                paths.dedup();
                paths.into()
            }));
        }
        let own_patterns: Vec<InputPattern> = listed
            .inputs
            .iter()
            .cloned()
            .map(InputPattern::from)
            .collect();
        let own = inputs::resolve(
            &own_patterns,
            listed.package.as_deref(),
            &tree.graph,
            &tree.tracked,
        )
        .map_err(|e| Error::Invalid(e.to_string()))?;
        let mut combined: BTreeSet<String> = base.iter().cloned().collect();
        combined.extend(own);
        Ok(inputs::outermost(combined).into())
    }

    /// The patterns every check of a family hashes: its inputs and those of the products it
    /// needs. With observed reads, a product's path patterns are left out and its crate
    /// patterns kept: a product lists the files its build reads so that it is rebuilt when they
    /// change, and the observed reads already name every repository file a Cargo build read.
    pub(super) fn check_patterns(&self, family: &Family, observed: bool) -> Vec<InputPattern> {
        let (mut patterns, inherited) = self.split_patterns(family, observed);
        patterns.extend(inherited);
        patterns
    }

    /// [`Self::check_patterns`] in two parts: the family's own inputs, and those it inherits
    /// from the products it needs.
    fn split_patterns(
        &self,
        family: &Family,
        observed: bool,
    ) -> (Vec<InputPattern>, Vec<InputPattern>) {
        let mut inherited = hash::product_patterns(family, &self.settings.manifest);
        if observed {
            inherited.retain(|p| !matches!(p, InputPattern::Path(_)));
        }
        (family.inputs.clone(), inherited)
    }

    /// The check's key from the object IDs of its paths, sorted by path.
    pub(super) fn keyed(
        &self,
        family: &Family,
        listed: Listed,
        ids: Arc<[(String, Oid)]>,
        reads: RunReads,
    ) -> Keyed {
        let key = ResultKey {
            check: listed.check.clone(),
            hash: self.hash(family, &ids, listed.digest.as_deref()),
            platform: hash::platform(&family.platforms, self.settings.os),
        };
        Keyed {
            listed,
            key,
            inputs: ids,
            reads,
        }
    }
}

/// A family's `digest_inputs` as path patterns that `inputs::uncovered` can drop from a digested
/// check's inherited paths: each `crate:` or `crate-lib:` pattern becomes the paths it resolves
/// to (its packages' directories, without `tests/`, `benches/` and `examples/` for
/// `crate-lib:`, and the workspace's manifest, lock file and toolchain file), and a path pattern
/// stays as it is. A family can then name the same crates as the product whose build its
/// digests come from. Before, a crate pattern covered nothing, so the `script` family had to
/// name `engine/**`, which also holds packages its build never reads: an edit to a benchmark
/// crate or to an engine crate's tests kept the family in scope and replayed every card moment
/// to relist it.
fn digest_cover(patterns: &[InputPattern], tree: &OpenTree) -> Result<Vec<InputPattern>> {
    let mut covered = Vec::with_capacity(patterns.len());
    for pattern in patterns {
        match pattern {
            InputPattern::Path(_) => covered.push(pattern.clone()),
            _ => covered.extend(
                inputs::resolve(
                    std::slice::from_ref(pattern),
                    None,
                    &tree.graph,
                    &tree.tracked,
                )
                .map_err(|e| Error::Invalid(e.to_string()))?
                .into_iter()
                .map(InputPattern::Path),
            ),
        }
    }
    Ok(covered)
}

/// The failure of a check its listing refused for `why`. A missing calibration digest says the
/// machine could not be measured when the family was listed, which a later listing usually can.
/// Reporting it as an invalid manifest entry filed tickets that workers closed with nothing to
/// change, so it is an incomplete check instead.
fn refusal(check: &CheckName, why: &str) -> Failure {
    let error = Error::Invalid(why.to_owned());
    if why.ends_with(NO_CALIBRATION_DIGEST) {
        incomplete(check, &error)
    } else {
        invalid_entry(check, &error)
    }
}
