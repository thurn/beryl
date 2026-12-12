//! The simulator's `builds` part: trees, the cost of building each product in a tree, and the
//! result cache, which answers a check whose inputs it has seen.
//!
//! - [`trees`]: each machine's build trees and the daemon's lease choice.
//! - [`cost`]: cold and warm build costs, fitted from the snapshot's build records.
//! - [`inputs`]: what each product and family reads, from the manifests in force.
//! - [`cache`]: which checks a landing affects, and whether a result is cached at a commit.
//!
//! Each of those modules lists its own assumptions. This one makes these:
//!
//! - **Fit window.** Build costs and the result cache's probabilities are both fitted on the
//!   records from the snapshot's warm-up start to `sim.fit_to` (by default the end of the
//!   calibration window, 2026-12-08 00:00 PT), whatever window the scenario measures. A run over
//!   the held-out days therefore fits on the same records as one over the calibration days, and a
//!   scenario that starts in the held-out window cannot set a later `fit_to`
//!   (`Scenario::validate`). Evidence: the cache's probability is a rate per round, steady over
//!   the warm-up and calibration days, so the longer window only adds rounds.
//! - **The cache follows `staging` exactly.** The gate and tip parts call [`Builds::sync`]
//!   before they ask a question, so a commit landed earlier in the same millisecond (its
//!   `StagingMoved` event is still queued) counts. Evidence: the gate's landing pushes the commit and
//!   schedules `StagingMoved` at the same time, so the event always follows the push.
//! - **Shared tip builds.** With `tip.shared_builds` (the default, as tip verification has
//!   behaved since 2026-12-05 07:45 PT) a tip round's phases build each product once per commit.
//!   With it off, each family that needs a product builds it on its own, as before that.
//! - **Ratio adjustment.** A recorded build keeps its recorded CPU seconds times
//!   `cost(scenario) / cost(history)` ([`adjust_recorded`]); with no history cost the model's
//!   cost is used directly.
//! - **Replaced builds.** `checks.replace.<family>.build_cost` scales a product's build by the
//!   largest share among the families that need it (1 for a family with no replacement), so a
//!   product that a family still needs as it is keeps its full cost. The caller passes that share
//!   to [`Builds::build_cost`], since the families' needs belong to the manifests the gate reads.
//!   No replacement has been built yet, so the share is the scenario's estimate, not a measurement.

pub mod cache;
pub mod cost;
pub mod inputs;
pub mod trees;

use std::collections::BTreeSet;

use crate::events::{CommitId, Effects, Event, MachineId, Part, TicketId, TreeId};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;

use cache::{ResultCache, measure_probability};
use cost::{BuildCosts, fit_build_costs};
use inputs::Inputs;
use trees::Trees;

/// One build a tip round starts: a product, for one family when builds are not shared.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TipBuild {
    pub product: String,
    pub family: Option<String>,
}

/// The builds part.
#[derive(Debug, Default)]
pub struct Builds {
    pub trees: Trees,
    pub costs: BuildCosts,
    pub cache: ResultCache,
    /// Each machine's kind (`fleet` or `cloud`), by index.
    kinds: Vec<String>,
    shared: bool,
}

/// `cache` with a result from before the run for each check with a recorded median cost (see
/// `cache`'s assumptions).
fn seeded_cache(snapshot: &Snapshot, mut cache: ResultCache) -> ResultCache {
    cache.seed_results(
        snapshot
            .checks
            .iter()
            .filter(|c| c.median_cost.is_some())
            .map(|c| c.name.as_str()),
    );
    cache
}

impl Builds {
    pub fn new(snapshot: &Snapshot, scenario: &Scenario, seed: u64) -> Self {
        let warmup = SimTime::from_timestamp(snapshot.meta.warmup_from);
        let fit = (
            warmup,
            scenario
                .fit_to()
                .unwrap_or(SimTime::from_timestamp(snapshot.meta.window_to)),
        );
        let inputs = Inputs::from_snapshot(snapshot);
        let families = snapshot
            .checks
            .iter()
            .map(|c| (c.name.clone(), c.family.clone()))
            .collect();
        Builds {
            trees: Trees::new(
                &snapshot
                    .machines
                    .iter()
                    .map(|m| m.tree_slots)
                    .collect::<Vec<_>>(),
            ),
            costs: fit_build_costs(snapshot, fit),
            cache: seeded_cache(
                snapshot,
                ResultCache::new(seed, inputs, measure_probability(snapshot, fit), families),
            ),
            kinds: snapshot.machines.iter().map(|m| m.kind.clone()).collect(),
            shared: scenario.tip.shared_builds,
        }
    }

    /// A part with the costs, cache and machines given, for tests.
    pub fn with_parts(
        trees: Trees,
        costs: BuildCosts,
        cache: ResultCache,
        kinds: Vec<String>,
        shared_builds: bool,
    ) -> Self {
        Builds {
            trees,
            costs,
            cache,
            kinds,
            shared: shared_builds,
        }
    }

    /// Notes every commit of `staging` the cache has not seen. Callers sync before each query,
    /// so a landing made earlier in the same millisecond already counts: without it
    /// [`Builds::behind`] undercounts and [`cache::ResultCache::cached`] treats the newest
    /// landing as touching nothing.
    pub fn sync(&mut self, staging: &[crate::state::SimCommit]) {
        for commit in staging.iter().skip(self.cache.changed().len()) {
            self.cache.note_commit(&commit.files);
        }
    }

    /// The landings after `built` up to `commit` that touch an input of `product`.
    pub fn behind(&self, product: &str, built: CommitId, commit: CommitId) -> u32 {
        let changed = self.cache.changed();
        let end = (commit.0 as usize + 1).min(changed.len());
        let start = (built.0 as usize + 1).min(end);
        let n = changed[start..end]
            .iter()
            .filter(|c| self.cache.inputs().product_touched(product, c))
            .count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    /// CPU seconds, on a machine of speed 1.0, to bring `product` up to date in `tree` at
    /// `commit`, times `share` (the product's `checks.replace.<family>.build_cost`, 1 when no
    /// replacement changes it), and the most cores the build can use at once.
    pub fn build_cost(
        &self,
        product: &str,
        tree: TreeId,
        commit: CommitId,
        share: f64,
    ) -> (f64, f64) {
        let found = self.trees.get(tree);
        let kind = found
            .and_then(|t| self.kinds.get(t.machine.0 as usize))
            .map_or("fleet", String::as_str);
        let behind = found
            .and_then(|t| t.built.get(product))
            .filter(|built| **built <= commit)
            .map(|built| self.behind(product, *built, commit));
        (
            self.costs.cost(product, kind, behind) * share,
            self.costs.parallel(product),
        )
    }

    /// Leases a tree of `machine` to `ticket` at the current tip (see [`trees`]).
    pub fn lease(
        &mut self,
        machine: MachineId,
        ticket: TicketId,
        tip: CommitId,
        compiles: bool,
    ) -> Option<TreeId> {
        self.trees.lease(machine, ticket, tip, compiles)
    }

    /// The builds a tip round at one commit starts, for `needs`: each family with the products
    /// it needs. One per product when builds are shared, else one per family and product.
    pub fn tip_builds(&self, needs: &[(String, Vec<String>)]) -> Vec<TipBuild> {
        let mut out = BTreeSet::new();
        for (family, products) in needs {
            for product in products {
                out.insert(TipBuild {
                    product: product.clone(),
                    family: (!self.shared).then(|| family.clone()),
                });
            }
        }
        out.into_iter().collect()
    }

    /// What the part built from the snapshot: each product's fitted costs and each family's
    /// probability of being affected, for `ignite-sim run --explain builds`.
    pub fn explain(&self) -> String {
        format!("{}{}", self.costs.explain(), self.cache.explain())
    }
}

/// A recorded build's CPU seconds under the scenario: `recorded` times
/// `scenario / history`, the ratio of the model's costs, or `scenario` when the model gives the
/// history no cost.
pub fn adjust_recorded(recorded: f64, scenario: f64, history: f64) -> f64 {
    if history > 0.0 {
        recorded * scenario / history
    } else {
        scenario
    }
}

impl Part for Builds {
    fn handle(&mut self, _now: SimTime, ev: &Event, state: &mut State, _fx: &mut Effects) {
        if let Event::ScenarioChange(_) = ev {
            // A `[[change]]` of `tip.shared_builds` (as on 2026-12-05) applies from its time.
            self.shared = state.scenario.tip.shared_builds;
        }
        // A landing pushes its commit and schedules `StagingMoved` for later in the same
        // millisecond, and other events of that millisecond may run first, so every part that
        // asks the cache syncs it itself ([`Builds::sync`]). Syncing here too keeps it current
        // for parts that do not.
        self.sync(&state.staging);
    }
}

#[cfg(test)]
mod tests;
