//! Per-check digest-change gating.
//!
//! A family with `digest_changes_run_in_gate = true` emits a per-check `digest` derived from its
//! inputs such as one scene's allowance entry in a fault list. When a change touches the
//! family's digest gate paths, Ignite compares each check's digest against the base commit's kept
//! listing. Checks in scope with a new or changed digest are forced into the gate
//! (`Why::DigestChanged`).
//!
//! Such a check runs on the landing machine, and that run alone decides. A landing gate considers
//! only the families its machine runs, so a family that lists this machine's system, even as
//! deferred, needs no result from another system: tip verification runs the family's other
//! required platforms (named `platforms` minus `defer_platforms`) before `master` moves, and
//! files a regression for a failure there.
//!
//! Seen on 2026-12-11: a Commander desktop layout change to a client profile was finished on
//! Linux, whose gate then refused it for want of a cached macOS pass of the interface checks
//! whose digests changed. The ticket waited hours for a Mac, and the Mac that claimed it was over
//! its build-ticket limit and gave it back. The gate no longer looks up other systems' results.

use std::collections::{BTreeSet, HashMap};

use ignite_core::ids::{CheckName, Commit, InputHash};
use ignite_core::inputs;
use ignite_core::manifest::{Family, InputPattern};
use ignite_core::protocol::hub::ListingKey;

use super::listings::Kept;
use super::{Checks, OpenTree, Prepared};
use crate::server::Context;

/// Baseline listings captured before listing the candidate in families whose digest gate this
/// change triggers.
#[derive(Default)]
pub(super) struct DigestBaselines<'a> {
    by_family: HashMap<String, Baseline<'a>>,
}

struct Baseline<'a> {
    patterns: Vec<&'a str>,
    listing: Option<Kept>,
}

impl<'a> DigestBaselines<'a> {
    /// Captures the base commit's kept listing for each family in `among` whose
    /// `digest_changes_run_in_gate` applies to `changed`.
    pub(super) fn capture(
        checks: &Checks,
        ctx: &Context,
        tree: &OpenTree,
        among: &[(&str, &'a Family)],
        changed: &[String],
    ) -> Self {
        let relevant: Vec<_> = among
            .iter()
            .filter_map(|&(name, family)| {
                let patterns = family.digest_gate_patterns(changed);
                (!patterns.is_empty()).then_some((name, family, patterns))
            })
            .collect();
        if relevant.is_empty() {
            return Self::default();
        }
        let base = base_commit(checks, ctx, tree);
        let mut by_family = HashMap::new();
        for (name, family, patterns) in relevant {
            let listing = base
                .as_ref()
                .and_then(|commit| base_listing(checks, ctx, tree, name, family, commit, changed))
                // A gate scoped to a few checks can afford to run them all without a baseline,
                // which also keeps a retry from comparing the candidate with its own listing (the
                // latest listing may already describe it after an earlier gate attempt). A gate
                // over every check (`**`, the default trigger or an explicit key) cannot, so it
                // compares with the latest listing.
                .or_else(|| {
                    if patterns.contains(&"**") {
                        checks.latest_listing(name)
                    } else {
                        None
                    }
                });
            by_family.insert(name.to_owned(), Baseline { patterns, listing });
        }
        Self { by_family }
    }

    /// Checks in `prepared` whose `digest` differs from the captured baseline listing.
    ///
    /// When no baseline listing was available, every check in the matching scope is returned.
    pub(super) fn changed_checks(&self, prepared: &[Prepared]) -> BTreeSet<CheckName> {
        let mut changed = BTreeSet::new();
        if self.by_family.is_empty() {
            return changed;
        }
        for part in prepared {
            let Some(baseline) = self.by_family.get(&part.family) else {
                continue;
            };
            let base_digests: HashMap<&CheckName, Option<&str>> = baseline
                .listing
                .iter()
                .flat_map(|kept| &kept.checks)
                .map(|listed| (&listed.check, listed.digest.as_deref()))
                .collect();
            for keyed in &part.keyed {
                let check = &keyed.listed.check;
                if baseline
                    .patterns
                    .iter()
                    .any(|pattern| inputs::path_matches(pattern, check.as_str()))
                    && base_digests.get(check).copied() != Some(keyed.listed.digest.as_deref())
                {
                    changed.insert(check.clone());
                }
            }
        }
        changed
    }
}

fn base_commit(checks: &Checks, ctx: &Context, tree: &OpenTree) -> Option<Commit> {
    let tip = ctx
        .git
        .known_tip(&ctx.config.repository.staging)
        .or_else(|_| ctx.git.tip(&ctx.config.repository.staging))
        .ok()?;
    let head = checks.trees.head(&tree.path).ok();
    match head {
        Some(head) => Some(ctx.git.merge_base(&tree.path, &head, &tip).unwrap_or(tip)),
        None => Some(tip),
    }
}

fn base_listing(
    checks: &Checks,
    ctx: &Context,
    tree: &OpenTree,
    name: &str,
    family: &Family,
    base: &Commit,
    changed: &[String],
) -> Option<Kept> {
    let listing = checks.listing_patterns(family);
    let closure = checks.closure_packages(family, &listing, &tree.graph);
    let patterns: Vec<InputPattern> = listing
        .into_iter()
        .flat_map(|pattern| match pattern {
            InputPattern::CrateClosure => closure
                .iter()
                .map(|p| InputPattern::Crate(p.clone()))
                .collect(),
            other => vec![other],
        })
        .collect();
    let changed_at_base = ctx.git.object_ids_at(&tree.path, base, changed).ok()?;
    let changed_paths: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
    let mut tracked: Vec<String> = tree
        .tracked
        .iter()
        .filter(|path| !changed_paths.contains(path.as_str()))
        .cloned()
        .collect();
    tracked.extend(changed_at_base.into_iter().map(|(path, _)| path));
    tracked.sort();
    let paths = inputs::resolve(&patterns, None, &tree.graph, &tracked).ok()?;
    let mut ids = ctx.git.object_ids_at(&tree.path, base, &paths).ok()?;
    if family.listing_ignores_comments {
        ids = Checks::listing_ids_at(ctx, tree, &tracked, ids, base, changed);
    }
    ids.sort();
    let mut platforms = vec![checks.settings.os];
    for req_os in family.required_platforms() {
        if !platforms.contains(&req_os) {
            platforms.push(req_os);
        }
    }
    let keys: Vec<ListingKey> = platforms
        .into_iter()
        .map(|os| {
            let platform = ignite_core::hash::platform(&family.platforms, os);
            let hash: InputHash = checks.hash_for(family, &ids, None, platform);
            ListingKey {
                family: name.to_owned(),
                hash,
            }
        })
        .collect();
    let answers = checks.cache.listings(&keys);
    answers
        .into_iter()
        .flatten()
        .find_map(|text| serde_json::from_str::<Kept>(&text).ok())
}
