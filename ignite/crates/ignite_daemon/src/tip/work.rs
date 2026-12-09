//! The real [`TipWork`]: the check runner in a leased landing tree, and the landings from git.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use ignite_core::ids::{CheckName, Commit, TicketId, TreeId};
use ignite_core::protocol::hub::IncompleteReason;
use ignite_core::protocol::{Class, Outcome};
use ignite_core::traits::{Clock, Error, Reserve, Result};

use ignite_git::changed::CommitPaths;

use super::{
    BatchTarget, CachedTipSet, ListingPhase, TipCheck, TipLanding, TipRun, TipSet, TipWork,
};
use crate::checks::{BUILD_FAILED, CheckRun, Checks, RunOptions, Scoring};
use crate::land::env::{GateTree, LandTrees};
use crate::server::Context;

/// How long a tip round waits for a landing tree before it leaves a family's checks for a later
/// round. A landing, another family or an attribution probe can free a tree in the meantime.
const TREE_WAIT_S: f64 = 900.0;

/// How often a tip round that waits for a landing tree asks for one again.
const TREE_POLL: Duration = Duration::from_secs(5);

/// Lists and runs checks with [`Checks`] in a landing tree leased at the commit. In the daemon
/// the trees are the machine's own; in a tip round's verb process they are leased from the
/// daemon (see `crate::verbproc`), owned by the round's handle, so a restarted daemon keeps them.
pub struct CheckTipWork {
    pub checks: Arc<Checks>,
    pub trees: Arc<dyn LandTrees>,
    /// How many landing trees the machine has.
    pub landing_trees: usize,
    /// The class its listings, builds and runs ask for cores in: `tip` for tip rounds, whose
    /// work may draw on the tip reserve before `master` moves, and `batch` for a release
    /// candidate run (see `crate::candidate`), which never does.
    pub class: Class,
}

/// A landing tree held until every worker in the phase has finished using it.
pub struct BatchTree {
    id: TreeId,
    trees: Arc<dyn LandTrees>,
    commit: Commit,
}

impl BatchTree {
    pub(crate) fn id(&self) -> &TreeId {
        &self.id
    }
}

impl Drop for BatchTree {
    fn drop(&mut self) {
        if let Err(error) = self.trees.release_landing(&self.id, Some(&self.commit)) {
            eprintln!(
                "ignite: cannot release {} after tip checks: {error}",
                self.id
            );
        }
    }
}

impl CheckTipWork {
    /// Leases a landing tree at `commit` for `holder`, calls `f` with it and frees it again.
    /// Leases that may be held at once need holders of their own: a lease owned by a handle is
    /// given back to the same handle and holder (see `crate::trees`). Among free trees it
    /// prefers the one that built the most of `products` nearest `commit`, so that a family's
    /// build reuses what an earlier round built. It waits while no tree can be leased without
    /// using the one reserved for landings (see [`wait_for_tree`]).
    fn at_for<T>(
        &self,
        ctx: &Context,
        holder: &str,
        commit: &Commit,
        products: &[String],
        f: impl FnOnce(&TreeId) -> T,
    ) -> Result<T> {
        let lease = self.wait_for_lease(ctx, holder, commit, products)?;
        let value = f(&lease.tree);
        self.trees.release_landing(&lease.tree, Some(commit))?;
        Ok(value)
    }

    fn wait_for_lease(
        &self,
        ctx: &Context,
        holder: &str,
        commit: &Commit,
        products: &[String],
    ) -> Result<GateTree> {
        wait_for_tree(
            ctx.clock.as_ref(),
            || self.try_lease(holder, commit, products),
            || std::thread::sleep(TREE_POLL),
        )
    }

    /// Attribution probes can hold trees while tip checks run. Reserve a tree when taking
    /// each lease so that a replay recheck can still run. On a one-tree machine, tip checks
    /// need the only tree to make progress.
    fn try_lease(
        &self,
        holder: &str,
        commit: &Commit,
        products: &[String],
    ) -> Result<Option<GateTree>> {
        let keep_free = usize::from(self.landing_trees > 1);
        if products.is_empty() {
            self.trees.lease_landing_keeping(holder, commit, keep_free)
        } else {
            self.trees
                .lease_landing_for_products_keeping(holder, commit, products, keep_free)
        }
    }

    /// The products each family needs, by family name, to tell which build a check waits on.
    fn family_needs(&self) -> HashMap<String, Vec<String>> {
        self.checks
            .families()
            .map(|(name, family)| (name.to_owned(), family.needs.clone()))
            .collect()
    }

    /// The families declared `builds = true`, whose checks fail when the code does not compile.
    fn build_families(&self) -> HashSet<String> {
        self.checks
            .families()
            .filter(|(_, family)| family.builds)
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    /// The products that families for which `wanted` holds build to list or run their checks.
    fn products_for(&self, wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let products: std::collections::BTreeSet<_> = self
            .checks
            .families()
            .filter(|(name, _)| wanted(name))
            .flat_map(|(_, family)| {
                family
                    .needs
                    .iter()
                    .chain(family.list_needs.iter().flatten())
            })
            .cloned()
            .collect();
        products.into_iter().collect()
    }

    /// [`CheckTipWork::at_for`] for one lease at a time, as listing and single runs take, in
    /// the free tree that holds the most of `products` at `commit`.
    ///
    /// Asking for no product gave the tree whose checkout was nearest the commit. A landing
    /// that had just reset a tree to a newer commit made that tree look as near as the one the
    /// round had built in, so a tip round's second pass at the same commit listed and reran
    /// its cached failures in the other tree and built `client` there from scratch: on
    /// 2026-12-09 cygnus built it in landing-2 and then in landing-1 for one commit, 585 and
    /// 1,155 CPU-seconds.
    fn at<T>(
        &self,
        ctx: &Context,
        commit: &Commit,
        products: &[String],
        f: impl FnOnce(&TreeId) -> T,
    ) -> Result<T> {
        self.at_for(ctx, &format!("tip {commit}"), commit, products, f)
    }
}

impl TipWork for CheckTipWork {
    fn checks(&self, ctx: &Context, commit: &Commit, phase: ListingPhase) -> Result<TipSet> {
        let products = self.products_for(|_| true);
        self.at(ctx, commit, &products, |tree| {
            self.checks
                .regression_checks_for(ctx, tree, phase, self.class)
        })?
    }

    fn check_states(
        &self,
        _ctx: &Context,
        family: &str,
    ) -> Result<HashMap<CheckName, ignite_core::protocol::hub::CheckState>> {
        self.checks.check_states(family)
    }

    fn cached_checks(&self, ctx: &Context, commit: &Commit) -> Result<Option<CachedTipSet>> {
        let Some(lease) = self.try_lease(&format!("tip ancestor {commit}"), commit, &[])? else {
            return Ok(None);
        };
        let listing = self.checks.cached_regression_checks(ctx, &lease.tree);
        self.trees.release_landing(&lease.tree, Some(commit))?;
        listing.map(Some)
    }

    fn run(
        &self,
        ctx: &Context,
        commit: &Commit,
        checks: &[CheckName],
        rerun: bool,
        pre_move: bool,
    ) -> Vec<TipRun> {
        let options = options(rerun, pre_move, self.class);
        let products =
            self.products_for(|family| checks.iter().any(|check| check.family() == family));
        match self.at(ctx, commit, &products, |tree| {
            self.checks.run(ctx, tree, checks, &options)
        }) {
            Ok(run) => tip_runs(&run, &self.family_needs(), &self.build_families()),
            Err(error) => not_run(checks.iter(), &error),
        }
    }

    fn lease_batch_tree(
        &self,
        ctx: &Context,
        commit: &Commit,
        families: &[String],
    ) -> Result<Option<BatchTree>> {
        if self.class != Class::Tip {
            return Ok(None);
        }
        let products = self.products_for(|name| families.iter().any(|family| family == name));
        let lease =
            self.wait_for_lease(ctx, &format!("tip batches {commit}"), commit, &products)?;
        Ok(Some(BatchTree {
            id: lease.tree,
            trees: self.trees.clone(),
            commit: commit.clone(),
        }))
    }

    fn run_batches(
        &self,
        ctx: &Context,
        target: BatchTarget<'_>,
        family: &str,
        batches: &[(u32, Vec<CheckName>)],
        callbacks: &crate::checks::BatchCallbacks<'_>,
        pre_move: bool,
    ) -> (Vec<TipRun>, usize) {
        let options = options(false, pre_move, self.class);
        let needs = self.family_needs();
        let run = |tree: &TreeId| {
            self.checks
                .run_batches(ctx, tree, family, batches, &options, callbacks)
        };
        let ran = if let Some(tree) = target.tree {
            Ok(run(tree))
        } else {
            let products = needs.get(family).map(Vec::as_slice).unwrap_or_default();
            self.at_for(
                ctx,
                &format!("tip {} {family}", target.commit),
                target.commit,
                products,
                run,
            )
        };
        match ran {
            Ok((run, ran)) => (tip_runs(&run, &needs, &self.build_families()), ran),
            Err(error) => (
                not_run(batches.iter().flat_map(|(_, names)| names), &error),
                0,
            ),
        }
    }

    fn covered_by(&self) -> std::collections::BTreeMap<String, String> {
        self.checks.covered_by().clone()
    }

    fn single_batch(&self) -> std::collections::BTreeSet<String> {
        self.checks.single_batch()
    }

    fn family_budgets(
        &self,
    ) -> std::collections::BTreeMap<String, ignite_core::family_budget::FamilyBudget> {
        self.checks
            .families()
            .filter_map(|(name, family)| Some((name.to_owned(), family.budget?)))
            .collect()
    }

    fn exploration_families(&self) -> std::collections::BTreeSet<String> {
        self.checks.exploration_families()
    }

    /// Keeps the existing limit on concurrent families, which compete for the same cores.
    fn parallel(&self) -> usize {
        self.landing_trees.saturating_sub(1).max(1)
    }

    /// The paths the commits after `from` changed, read with git, and the hub's record of each
    /// check, in a landing tree at `to`. A failure is logged and leaves the round unbudgeted.
    fn scoring(
        &self,
        ctx: &Context,
        from: &Commit,
        to: &Commit,
        checks: &[&TipCheck],
    ) -> Option<Scoring> {
        let scored = ignite_git::changed::commits(&ctx.repo, from, to).and_then(|commits| {
            let mut changed: Vec<String> = commits.into_iter().flat_map(|c| c.paths).collect();
            changed.sort();
            changed.dedup();
            let named: Vec<(CheckName, String)> = checks
                .iter()
                .map(|c| (c.check.clone(), c.family.clone()))
                .collect();
            self.at(ctx, to, &[], |tree| {
                self.checks.scoring(ctx, tree, &changed, &named)
            })?
        });
        scored
            .inspect_err(|error| {
                eprintln!("ignite: tip {to}: checks not scored, all run before master: {error}");
            })
            .ok()
    }

    /// The first-parent commits between the two, grouped by the ticket whose landing the hub
    /// recorded for each.
    fn landings(&self, ctx: &Context, from: &Commit, to: &Commit) -> Result<Vec<TipLanding>> {
        ticketed_landings(ctx, ignite_git::changed::commits(&ctx.repo, from, to)?)
    }

    fn proven_checks(
        &self,
        rules: &ignite_core::config::Rules,
    ) -> std::collections::BTreeSet<CheckName> {
        self.checks.proven_checks(rules)
    }
}

/// Groups `commits`, oldest first, into landings by the ticket the hub says landed each one.
/// Each commit no landing recorded, such as a push by hand, is a landing of its own with no
/// ticket.
///
/// Grouping a run of unrecorded commits into one landing made a culprit search see one
/// candidate where there were dozens: the commits pushed before the hub recorded landings were
/// all blamed at once, with nothing run, and the regression ticket named the tip as the first
/// bad commit.
pub fn ticketed_landings(ctx: &Context, commits: Vec<CommitPaths>) -> Result<Vec<TipLanding>> {
    let shas: Vec<Commit> = commits.iter().map(|c| c.commit.clone()).collect();
    let owners: HashMap<Commit, (TicketId, Option<Commit>)> = ctx
        .hub
        .landed_commits(&shas)?
        .into_iter()
        .map(|landed| (landed.commit, (landed.ticket, landed.gated_base)))
        .collect();
    let owner = |i: usize| owners.get(&shas[i]).map(|(ticket, _)| ticket);
    let ends: Vec<Commit> = (0..shas.len())
        .filter(|&i| i + 1 == shas.len() || owner(i).is_none() || owner(i) != owner(i + 1))
        .map(|i| shas[i].clone())
        .collect();
    Ok(ignite_git::changed::group(commits, &ends)
        .into_iter()
        .map(|landing| {
            let owner = landing.commits.last().and_then(|c| owners.get(c));
            TipLanding {
                ticket: owner.map(|(ticket, _)| ticket.clone()),
                gated_base: owner.and_then(|(_, base)| base.clone()),
                commits: landing.commits,
                paths: landing.paths,
            }
        })
        .collect())
}

/// How a tip round runs checks. Before `master` moves, the round's builds and commands may draw
/// on the cores the machine keeps for tip work (`Reserve::TipRound`), so that agents holding
/// every other core cannot hold `master` back. So do culprit searches and reverts
/// (`TipVerifier::probe`), which the tip loop waits for. Checks past the budget, after `master`
/// moves, take free cores like any other `tip` work. Work in another class, such as a release
/// candidate run's, never draws on the reserve.
fn options(rerun: bool, pre_move: bool, class: Class) -> RunOptions {
    RunOptions {
        verb: "tip".to_owned(),
        class,
        rerun,
        ticket: None,
        session: None,
        reserve: (pre_move && class == Class::Tip).then_some(Reserve::TipRound),
    }
}

/// Each check's outcome from a run. A check that a failed build kept from running names the
/// product its own family needs that failed, so the round reports each build once instead of
/// once for each of its checks. `needs` lists the products of each family.
///
/// A check of a family in `builds` (declared `builds = true`) whose product failed to build
/// because the source does not compile fails, with the build's output, instead of waiting on
/// the build. On 2026-12-09 two landings that each compiled alone left `staging` with an array
/// of seven entries holding eight. Every build check waited on the failed build, so each round
/// waited instead of failing, and the broken-build revert, which only a failed build check
/// starts, never ran: `staging` did not compile for 90 minutes until a worker fixed it by hand.
/// A build the machine failed (one that never started, ran out of disk or memory, or was
/// ended) still waits, since the same inputs may build on the next try
/// (see `crate::build::repair::source_error`).
pub(super) fn tip_runs(
    run: &CheckRun,
    needs: &HashMap<String, Vec<String>>,
    builds: &HashSet<String>,
) -> Vec<TipRun> {
    let failed: HashMap<_, _> = run
        .failed_keys
        .iter()
        .map(|key| (&key.check, key))
        .collect();
    let build_of = |check: &CheckName| -> Option<(String, String)> {
        let products = needs
            .get(check.family())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let found = products
            .iter()
            .find_map(|p| run.build_failures.iter().find(|(failed, _)| failed == p));
        // A family the manifest no longer names still waits on a failed build.
        let found = found.or_else(|| run.build_failures.first().filter(|_| products.is_empty()));
        found.map(|(product, output)| (product.clone(), output.to_string_lossy().into_owned()))
    };
    run.outcomes
        .iter()
        .map(|&(ref check, outcome)| {
            let check = check.clone();
            let failure = run.failures.iter().find(|f| f.check == check);
            let mut output = failure.and_then(|f| f.output.clone());
            let unbuilt = outcome == Outcome::Incomplete
                && failure.is_some_and(|f| f.message.as_deref() == Some(BUILD_FAILED));
            if unbuilt && let Some((product, build_output)) = build_of(&check) {
                if builds.contains(check.family())
                    && std::fs::read_to_string(&build_output)
                        .is_ok_and(|text| crate::build::repair::source_error(&text))
                {
                    return TipRun {
                        input_hash: run.input_hashes.get(&check).cloned(),
                        check,
                        failure_key: None,
                        outcome: Outcome::Fail,
                        output: Some(build_output),
                        reason: None,
                        build: None,
                    };
                }
                return TipRun {
                    check,
                    input_hash: None,
                    failure_key: None,
                    outcome,
                    output: Some(build_output),
                    reason: None,
                    build: Some(product),
                };
            }
            // An incomplete check always has a reason for the hub's ticket; one that never got
            // to run, for a failed build say, was not reported by a command.
            // A failure whose run saved no output file still has the message the check printed,
            // which the regression ticket quotes instead of an empty section.
            let failure_key = if outcome == Outcome::Fail {
                output = output.take().or(failure.and_then(|f| f.message.clone()));
                failed.get(&check).copied().cloned()
            } else {
                None
            };
            let reason = (outcome == Outcome::Incomplete).then(|| {
                output = output.take().or(failure.and_then(|f| f.message.clone()));
                failure
                    .and_then(|f| f.reason)
                    .unwrap_or(IncompleteReason::Unreported)
            });
            TipRun {
                input_hash: run.input_hashes.get(&check).cloned(),
                failure_key,
                check,
                outcome,
                output,
                reason,
                build: None,
            }
        })
        .collect()
}

/// The checks of a run that could not start, such as when no landing tree was free.
pub(super) fn not_run<'a>(
    checks: impl Iterator<Item = &'a CheckName>,
    error: &Error,
) -> Vec<TipRun> {
    checks
        .map(|check| TipRun {
            check: check.clone(),
            input_hash: None,
            failure_key: None,
            outcome: Outcome::Incomplete,
            output: Some(error.to_string()),
            reason: None,
            build: None,
        })
        .collect()
}

/// Calls `lease` until it gives a landing tree, calling `nap` between asks, for up to
/// [`TREE_WAIT_S`] by `clock`.
///
/// A family that found every landing tree busy used to give up at once, and its checks came
/// back incomplete with no reason, so the round waited on them and rested ten minutes before
/// it tried the tip again. After a killed tip round left two landing trees leased, the next
/// round ran one family of six and `master` stayed put.
fn wait_for_tree<T>(
    clock: &dyn Clock,
    mut lease: impl FnMut() -> Result<Option<T>>,
    mut nap: impl FnMut(),
) -> Result<T> {
    let start = clock.now();
    loop {
        super::round::require_running()?;
        if let Some(tree) = lease()? {
            return Ok(tree);
        }
        if clock.now().seconds_since(start) >= TREE_WAIT_S {
            return Err(Error::Conflict(
                "no landing tree became available for the check run".to_owned(),
            ));
        }
        crate::steps::step("waiting for an available landing tree");
        nap();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;

    use ignite_core::fakes::FakeClock;
    use ignite_core::time::Timestamp;

    use super::*;
    use crate::checks::tip_test_runner;
    use crate::land::TestTrees;

    fn tip_work(landing_trees: usize) -> (Context, CheckTipWork) {
        let (ctx, checks) = tip_test_runner();
        let trees = TestTrees::default();
        trees
            .landing
            .lock()
            .unwrap()
            .extend((1..=landing_trees).map(|i| {
                let name = format!("landing-{i}");
                GateTree {
                    tree: name.parse().unwrap(),
                    path: PathBuf::from("/ignite-test-trees").join(name),
                }
            }));
        let work = CheckTipWork {
            checks,
            trees: Arc::new(trees),
            landing_trees,
            class: Class::Tip,
        };
        (ctx, work)
    }

    #[test]
    fn a_tip_family_cannot_lease_the_last_free_tree_for_its_products() {
        let (ctx, work) = tip_work(2);
        let tip = ctx.git.tip("staging").unwrap();
        let products = ["deps".to_owned()];

        assert!(
            work.try_lease("tip unit", &tip, &products)
                .unwrap()
                .is_some()
        );
        assert!(work.try_lease("tip rs", &tip, &products).unwrap().is_none());
        assert!(work.trees.lease_landing("land", &tip).unwrap().is_some());
    }

    #[test]
    fn families_in_a_tip_phase_request_their_shared_product_in_one_tree() {
        use ignite_core::fakes::FakeBuilds;

        let (mut ctx, work) = tip_work(3);
        let builds = Arc::new(FakeBuilds::default());
        ctx.builds = builds.clone();
        let tip = ctx.git.tip("staging").unwrap();
        let listing = work.checks(&ctx, &tip, ListingPhase::All).unwrap();
        let mut verifier = super::super::TipVerifier::new(Arc::new(work), "test".to_owned());
        verifier.record_listing(&listing);
        let required: Vec<_> = listing
            .checks
            .iter()
            .filter(|check| check.runnable)
            .collect();
        assert!(required.iter().any(|check| check.family == "unit"));
        assert!(required.iter().any(|check| check.family == "rs"));
        let previous = builds.requests().len();

        let (_, runs, _) = verifier
            .run_families(
                &ctx,
                &tip,
                &required,
                super::super::families::RunPhase::BeforeMaster,
            )
            .unwrap();

        assert_eq!(runs.len(), required.len());
        let requests = builds.requests();
        let trees: std::collections::BTreeSet<_> = requests[previous..]
            .iter()
            .filter(|(_, product, _)| product == "deps")
            .map(|(tree, _, _)| tree)
            .collect();
        assert_eq!(trees.len(), 1, "{requests:?}");
    }

    /// A tip round's second pass at a commit lists its families and reruns cached failures.
    /// Those leases named no product, so they took whichever tree's checkout was nearest the
    /// commit, and built the family's products again there when it was not the tree the first
    /// pass built them in. Each lease now names the products, so the tree that holds them wins.
    #[test]
    fn listing_and_rechecks_lease_the_tree_for_their_products() {
        use ignite_core::fakes::FakeBuilds;

        let (mut ctx, work) = tip_work(3);
        let builds = Arc::new(FakeBuilds::default());
        ctx.builds = builds.clone();
        let trees = Arc::new(TestTrees::default());
        let work = CheckTipWork {
            trees: trees.clone(),
            ..work
        };
        trees
            .landing
            .lock()
            .unwrap()
            .extend((1..=3).map(|i| GateTree {
                tree: format!("landing-{i}").parse().unwrap(),
                path: PathBuf::from("/ignite-test-trees").join(format!("landing-{i}")),
            }));
        let tip = ctx.git.tip("staging").unwrap();

        work.checks(&ctx, &tip, ListingPhase::All).unwrap();
        let runs = work.run(&ctx, &tip, &["unit:a".parse().unwrap()], true, true);

        assert_eq!(runs[0].outcome, Outcome::Pass);
        let asked = trees.products.lock().unwrap().clone();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(asked[0].contains(&"deps".to_owned()), "{asked:?}");
        assert_eq!(asked[1], ["deps".to_owned()]);
        // Both leases got the same tree, which built `deps` once.
        let requests = builds.requests();
        let deps: std::collections::BTreeSet<_> = requests
            .iter()
            .filter(|(_, product, _)| product == "deps")
            .map(|(tree, _, _)| tree.clone())
            .collect();
        assert_eq!(deps.len(), 1, "{requests:?}");
    }

    #[test]
    fn tip_checks_run_on_a_machine_with_one_landing_tree() {
        let (ctx, work) = tip_work(1);
        let tip = ctx.git.tip("staging").unwrap();

        let runs = work.run(&ctx, &tip, &["unit:a".parse().unwrap()], false, true);

        assert_eq!(runs[0].outcome, Outcome::Pass);
        assert!(work.cached_checks(&ctx, &tip).unwrap().is_some());
    }

    #[test]
    fn a_round_waits_for_a_busy_landing_tree() {
        let clock = FakeClock::new(Timestamp::from_millis(0));
        let asks = Cell::new(0);
        let tree = wait_for_tree(
            &clock,
            || {
                asks.set(asks.get() + 1);
                Ok((asks.get() == 3).then_some("landing-2"))
            },
            || clock.advance(5.0),
        );
        assert_eq!(tree.unwrap(), "landing-2");
        assert_eq!(asks.get(), 3);
    }

    #[test]
    fn a_round_gives_up_on_a_tree_that_stays_busy() {
        let clock = FakeClock::new(Timestamp::from_millis(0));
        let naps = Cell::new(0);
        let tree: Result<&str> = wait_for_tree(
            &clock,
            || Ok(None),
            || {
                naps.set(naps.get() + 1);
                clock.advance(5.0);
            },
        );
        assert!(matches!(tree, Err(Error::Conflict(_))));
        assert_eq!(naps.get(), 180);
    }
}
