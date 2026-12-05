//! Per-check digest-change gating and required-platform enforcement.
//!
//! A family with `digest_changes_run_in_gate = true` emits a per-check `digest` derived from its
//! `digest_inputs` (such as one scene's allowance entry in a fault list). When a change touches
//! `digest_inputs`, Ignite compares each check's digest against the base commit's kept listing:
//! only checks whose digest changed (including additions and deletions of an entry) are forced
//! into the gate (`Why::DigestChanged`).
//!
//! When such a check belongs to a family whose required platforms (named `platforms` minus
//! `defer_platforms`) include an OS other than this machine's OS, the gate checks the hub's
//! platform results for that exact `(check, input_hash, platform)` key:
//! - a cached `Pass` satisfies the required platform;
//! - a cached `Fail` blocks the landing with the required-platform reproduction;
//! - a cache miss blocks the landing and directs the worker to release with `--needs <os>`.

use std::collections::{BTreeSet, HashMap};

use ignite_core::config::Os;
use ignite_core::gate::{GatePlan, Why};
use ignite_core::ids::{CheckName, Commit, InputHash};
use ignite_core::inputs;
use ignite_core::manifest::{Family, InputPattern};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{ListingKey, ResultKey};

use super::listings::Kept;
use super::{CheckRun, Checks, Failure, OpenTree, Prepared};
use crate::server::Context;

/// Baseline listings captured before the candidate tree is listed, for families whose
/// `digest_inputs` this change touches.
#[derive(Default)]
pub(super) struct DigestBaselines {
    by_family: HashMap<String, Option<Kept>>,
}

impl DigestBaselines {
    /// Captures the base commit's kept listing for each family in `among` whose
    /// `digest_changes_run_in_gate` applies to `changed`.
    pub(super) fn capture(
        checks: &Checks,
        ctx: &Context,
        tree: &OpenTree,
        among: &[(&str, &Family)],
        changed: &[String],
    ) -> Self {
        let relevant: Vec<(&str, &Family)> = among
            .iter()
            .copied()
            .filter(|(_, family)| family.digest_inputs_touched(changed))
            .collect();
        if relevant.is_empty() {
            return Self::default();
        }
        let base = base_commit(checks, ctx, tree);
        let mut by_family = HashMap::new();
        for (name, family) in relevant {
            let kept = base
                .as_ref()
                .and_then(|commit| base_listing(checks, ctx, tree, name, family, commit))
                .or_else(|| checks.latest_listing(name));
            by_family.insert(name.to_owned(), kept);
        }
        Self { by_family }
    }

    /// Checks in `prepared` whose `digest` differs from the captured baseline listing.
    ///
    /// When a family had `digest_inputs` touched but no baseline listing existed anywhere, every
    /// check of that family is returned so the edit cannot slip through ungated.
    pub(super) fn changed_checks(&self, prepared: &[Prepared]) -> BTreeSet<CheckName> {
        let mut changed = BTreeSet::new();
        if self.by_family.is_empty() {
            return changed;
        }
        for part in prepared {
            let Some(baseline) = self.by_family.get(&part.family) else {
                continue;
            };
            match baseline {
                Some(kept) => {
                    let base_digests: HashMap<&CheckName, Option<&str>> = kept
                        .checks
                        .iter()
                        .map(|listed| (&listed.check, listed.digest.as_deref()))
                        .collect();
                    for keyed in &part.keyed {
                        let differs = match base_digests.get(&keyed.listed.check) {
                            Some(base_digest) => *base_digest != keyed.listed.digest.as_deref(),
                            None => true,
                        };
                        if differs {
                            changed.insert(keyed.listed.check.clone());
                        }
                    }
                }
                None => {
                    for keyed in &part.keyed {
                        changed.insert(keyed.listed.check.clone());
                    }
                }
            }
        }
        changed
    }
}

/// Checks cached results on every required platform other than this machine's OS for checks forced
/// by `Why::DigestChanged`. Records any required-platform failure or missing pass in `run` and
/// returns whether the gate is blocked.
pub(super) fn enforce_required_platforms(
    checks: &Checks,
    prepared: &[Prepared],
    gate_plan: &GatePlan,
    run: &mut CheckRun,
) -> bool {
    let mut by_check: HashMap<&CheckName, &super::Keyed> = HashMap::new();
    for part in prepared {
        for keyed in &part.keyed {
            by_check.insert(&keyed.listed.check, keyed);
        }
    }
    let mut pending: Vec<(&super::Keyed, Os, ResultKey)> = Vec::new();
    for planned in gate_plan.run.iter().chain(&gate_plan.cached) {
        if planned.why != Why::DigestChanged {
            continue;
        }
        let Some(declared) = checks
            .settings
            .manifest
            .families
            .get(planned.check.family())
        else {
            continue;
        };
        let family = &declared.family;
        let Some(keyed) = by_check.get(&planned.check).copied() else {
            continue;
        };
        for req_os in family.required_platforms() {
            if req_os == checks.settings.os {
                continue;
            }
            let hash = checks.hash_for(
                family,
                &keyed.inputs,
                keyed.listed.digest.as_deref(),
                Some(req_os),
            );
            let key = ResultKey {
                check: keyed.listed.check.clone(),
                hash,
                platform: Some(req_os),
            };
            pending.push((keyed, req_os, key));
        }
    }
    if pending.is_empty() {
        return false;
    }
    let keys: Vec<ResultKey> = pending.iter().map(|(_, _, key)| key.clone()).collect();
    let hits = checks.cache.lookup(&keys);
    let mut blocked = false;
    for ((keyed, req_os, key), hit) in pending.into_iter().zip(hits) {
        match hit {
            Some(cached) if cached.outcome == Outcome::Pass => {}
            Some(cached) if cached.outcome == Outcome::Fail => {
                blocked = true;
                run.foreign_platform_blocked = true;
                run.failed_keys.push(key);
                let detail = cached
                    .output
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let message = match detail {
                    Some(out) => format!("failed on required platform {req_os}: {out}"),
                    None => format!("failed on required platform {req_os}"),
                };
                run.finish(
                    &keyed.listed.check,
                    Outcome::Fail,
                    Some(Failure {
                        check: keyed.listed.check.clone(),
                        outcome: Outcome::Fail,
                        at: None,
                        message: Some(message),
                        output: None,
                        reason: None,
                    }),
                );
            }
            _ => {
                blocked = true;
                run.foreign_platform_blocked = true;
                let message = format!(
                    "requires a passing result on {req_os} (this machine runs {}); \
                     commit and run `ignite release --needs {req_os}`",
                    checks.settings.os
                );
                run.finish(
                    &keyed.listed.check,
                    Outcome::Incomplete,
                    Some(Failure {
                        check: keyed.listed.check.clone(),
                        outcome: Outcome::Incomplete,
                        at: None,
                        message: Some(message),
                        output: None,
                        reason: None,
                    }),
                );
            }
        }
    }
    blocked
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
    let paths = inputs::resolve(&patterns, None, &tree.graph, &tree.tracked).ok()?;
    let ids = ctx.git.object_ids_at(&tree.path, base, &paths).ok()?;
    let mut ids = Checks::listing_ids(ctx, tree, family, ids);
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
