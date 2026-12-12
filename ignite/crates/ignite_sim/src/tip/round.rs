//! One tip round on one machine: its steps, its verdicts, and the moves of `green` and `master`
//! that a passed step makes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ignite_core::protocol::Outcome;
use ignite_core::score::BILLIONS_PER_CPU_SECOND;

use crate::defects::Subject;
use crate::events::{CommitId, Effects, Logged, Stage};
use crate::scenario::PostMaster;
use crate::state::State;
use crate::time::SimTime;
use crate::world::Verb;

use super::{Found, Job, Tip, TipParts, plan};

/// Where a round is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Listing families and building their products.
    Prepare,
    BuildChecks,
    /// The checks before `master` moves.
    Before,
    /// The checks after `master` moves.
    After,
}

/// A round in progress.
#[derive(Debug)]
pub(super) struct Round {
    pub(super) commit: CommitId,
    phase: Phase,
    /// Commands of the current step still running.
    pub(super) pending: u32,
    /// Culprit searches of the round still running.
    pub(super) searching: u32,
    /// A check failed before `master` could move.
    pub(super) failed: bool,
    build_checks: Vec<String>,
    before: Vec<String>,
    /// The families whose checks run after `master` moves, with their checks, in name order.
    after: Vec<(String, Vec<String>)>,
    /// The areas the landings since `master` touched.
    areas: Vec<String>,
    /// Where `master` was when the round started: the last verified commit of a check that
    /// fails after the round moves `master`.
    pub(super) last_master: Option<CommitId>,
    /// Billions of instructions of the checks run before `master` moves.
    billions_before: f64,
    /// The checks the round verifies on its platform, cached ones included, in name order.
    verifiable: Arc<Vec<String>>,
    /// The checks of `verifiable` it runs after `master` moves.
    after_master: BTreeSet<String>,
    /// What each of the round's culprit searches named, `None` for a search that named none.
    pub(super) culprits: Vec<Option<CommitId>>,
    /// How many landings the round has reverted.
    pub(super) reverts: usize,
}

impl Round {
    /// The checks that must pass at a commit for `master` to move there: every check the round
    /// verifies on its platform except those it runs after `master` moves, cached ones included.
    pub(super) fn required(&self) -> impl Iterator<Item = &String> {
        self.verifiable
            .iter()
            .filter(|c| !self.after_master.contains(*c))
    }
}

impl Tip {
    /// Starts a round on `machine` at `commit`: lists, splits and builds.
    pub(super) fn start_round(
        &mut self,
        now: SimTime,
        machine: usize,
        commit: CommitId,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let platform = self.machines[machine].platform.clone();
        // Portable checks run on the first tip machine's platform alone, as the daemon claims
        // each once across machines.
        let portable = self
            .machines
            .first()
            .is_some_and(|m| m.platform == platform);
        let verifiable = self.verifiable(state, &platform, portable, parts);
        let checks = plan::to_verify(&verifiable, commit, &parts.builds.cache, &self.ran);
        let (build_checks, others): (Vec<String>, Vec<String>) = checks
            .into_iter()
            .partition(|c| self.catalog.is_build(self.catalog.family(state, c)));
        let first = state.master.map_or(0, |m| m.0 as usize + 1);
        let areas: Vec<String> = state
            .staging
            .iter()
            .take(commit.0 as usize + 1)
            .skip(first)
            .flat_map(|c| c.areas.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let frozen = self.frozen.as_ref().map(|(_, book)| book);
        let after = frozen.map_or_else(BTreeSet::new, |book| {
            self.catalog
                .after(book, state, &others, &areas, &self.ran, now)
        });
        let (later, before): (Vec<String>, Vec<String>) =
            others.into_iter().partition(|c| after.contains(c));
        let mut after_families: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if state.scenario.tip.post_master == PostMaster::Run {
            for check in later {
                after_families
                    .entry(self.catalog.family(state, &check).to_owned())
                    .or_default()
                    .push(check);
            }
        }
        // Listing and building cover every family the round runs before `master` moves.
        let families: BTreeSet<String> = build_checks
            .iter()
            .chain(&before)
            .map(|c| self.catalog.family(state, c).to_owned())
            .collect();
        let round = Round {
            commit,
            phase: Phase::Prepare,
            pending: 0,
            searching: 0,
            failed: false,
            build_checks,
            before,
            after: after_families.into_iter().collect(),
            areas,
            last_master: state.master,
            billions_before: 0.0,
            verifiable,
            after_master: after,
            culprits: Vec::new(),
            reverts: 0,
        };
        self.machines[machine].round = Some(round);
        let listing: f64 = families.iter().map(|f| self.catalog.listing(f)).sum();
        let mut started = 0;
        if listing > 0.0 {
            let job = Job::Round {
                machine,
                checks: Vec::new(),
            };
            let parallel = families.len() as f64;
            self.command(
                machine,
                Verb::Tip,
                None,
                listing,
                parallel,
                true,
                state,
                job,
                fx,
            );
            started += 1;
        }
        started += self.start_builds(machine, commit, &families, state, parts, fx);
        if let Some(round) = &mut self.machines[machine].round {
            round.pending = started;
        }
        self.advance(now, machine, state, parts, fx);
    }

    /// Starts the builds of the products `families` need that `machine` has not built at
    /// `commit`, and returns how many started.
    fn start_builds(
        &mut self,
        machine: usize,
        commit: CommitId,
        families: &BTreeSet<String>,
        state: &State,
        parts: &TipParts<'_>,
        fx: &mut Effects,
    ) -> u32 {
        let mut started = 0;
        let needs: Vec<(String, Vec<String>)> = families
            .iter()
            .map(|f| (f.clone(), self.catalog.needs(f).to_vec()))
            .collect();
        for build in parts.builds.tip_builds(&needs) {
            let m = &self.machines[machine];
            let built = m.built.get(&build.product).copied();
            if built == Some(commit) {
                continue;
            }
            let behind = built
                .filter(|b| *b <= commit)
                .map(|b| parts.builds.behind(&build.product, b, commit));
            let cpu_s = parts.builds.costs.cost(&build.product, &m.kind, behind);
            let parallel = parts.builds.costs.parallel(&build.product);
            let job = Job::Build {
                machine,
                product: build.product.clone(),
            };
            self.command(
                machine,
                Verb::Build,
                build.family,
                cpu_s,
                parallel,
                true,
                state,
                job,
                fx,
            );
            started += 1;
        }
        started
    }

    /// A step's command of `machine`'s round finished, with `checks` its checks.
    pub(super) fn round_step_done(
        &mut self,
        now: SimTime,
        machine: usize,
        checks: &[String],
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let Some(round) = &self.machines[machine].round else {
            return;
        };
        let (commit, phase, areas) = (round.commit, round.phase, round.areas.clone());
        let found = match phase {
            Phase::Prepare | Phase::BuildChecks => Found::Build,
            Phase::Before => Found::Before,
            Phase::After => Found::After,
        };
        let mut billions = 0.0;
        for check in checks {
            billions += plan::cost(state, check) * BILLIONS_PER_CPU_SECOND;
            self.verdict(now, machine, commit, check, found, &areas, state, parts, fx);
        }
        if let Some(round) = &mut self.machines[machine].round {
            round.pending = round.pending.saturating_sub(1);
            if phase == Phase::Before {
                round.billions_before += billions;
            }
        }
        self.advance(now, machine, state, parts, fx);
    }

    /// One check's verdict at `commit`, recorded, and a culprit search when it failed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn verdict(
        &mut self,
        now: SimTime,
        machine: usize,
        commit: CommitId,
        check: &str,
        found: Found,
        areas: &[String],
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let found_in = if found == Found::After {
            Stage::Post
        } else {
            Stage::Tip
        };
        let broken = parts
            .defects
            .run(now, found_in, Subject::Commit(commit), check, state, fx);
        let failed = parts.defects.verdict(check, broken, &mut self.rng) == Outcome::Fail;
        for area in areas {
            state.checks.record(check, area, failed);
        }
        parts.builds.cache.record_run(check, commit);
        let ran = self.ran.entry(check.to_owned()).or_default();
        ran.at = Some(now);
        ran.failing = failed;
        if !failed {
            ran.passed = ran.passed.max(Some(commit));
            return;
        }
        let in_round = found != Found::After
            && self.machines[machine]
                .round
                .as_ref()
                .is_some_and(|r| r.commit == commit);
        if let Some(round) = self.machines[machine].round.as_mut().filter(|_| in_round) {
            round.failed = true;
        }
        self.start_search(
            now, machine, commit, check, found, in_round, state, parts, fx,
        );
    }

    /// Moves `machine`'s round on while nothing of its current step is running.
    pub(super) fn advance(
        &mut self,
        now: SimTime,
        machine: usize,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        loop {
            let Some(round) = &mut self.machines[machine].round else {
                return;
            };
            if round.pending > 0 || round.searching > 0 {
                return;
            }
            let commit = round.commit;
            let checks = match round.phase {
                Phase::Prepare => {
                    round.phase = Phase::BuildChecks;
                    std::mem::take(&mut round.build_checks)
                }
                Phase::BuildChecks | Phase::Before if round.failed => {
                    return self.end_round(now, machine, false, state, parts, fx);
                }
                Phase::BuildChecks => {
                    round.phase = Phase::Before;
                    let before = std::mem::take(&mut round.before);
                    self.pass_green(now, machine, commit, state, fx);
                    before
                }
                Phase::Before => {
                    round.phase = Phase::After;
                    let billions = round.billions_before;
                    self.pass_master(now, machine, commit, billions, state, fx);
                    continue;
                }
                Phase::After => {
                    let newer = state.tip().is_some_and(|tip| tip > commit);
                    if newer || round.after.is_empty() {
                        return self.end_round(now, machine, true, state, parts, fx);
                    }
                    round.after.remove(0).1
                }
            };
            let before_master = !matches!(
                self.machines[machine].round.as_ref().map(|r| r.phase),
                Some(Phase::After)
            );
            let started = self.launch(machine, &checks, before_master, state, fx);
            if let Some(round) = &mut self.machines[machine].round {
                round.pending = started;
            }
        }
    }

    /// Starts `checks` in batches, family by family, and returns how many commands started.
    fn launch(
        &mut self,
        machine: usize,
        checks: &[String],
        before_master: bool,
        state: &State,
        fx: &mut Effects,
    ) -> u32 {
        let mut families: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for check in checks {
            families
                .entry(self.catalog.family(state, check).to_owned())
                .or_default()
                .push(check.clone());
        }
        let mut started = 0;
        for (family, checks) in families {
            for batch in plan::batches(state, &checks) {
                let cpu_s = batch.iter().map(|c| plan::cost(state, c)).sum();
                let parallel = batch.len() as f64;
                let job = Job::Round {
                    machine,
                    checks: batch,
                };
                let family = Some(family.clone());
                self.command(
                    machine,
                    Verb::Tip,
                    family,
                    cpu_s,
                    parallel,
                    before_master,
                    state,
                    job,
                    fx,
                );
                started += 1;
            }
        }
        started
    }

    fn end_round(
        &mut self,
        now: SimTime,
        machine: usize,
        passed: bool,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let m = &mut self.machines[machine];
        let Some(round) = m.round.take() else {
            return;
        };
        m.last = Some(round.commit);
        let id = m.id;
        if !passed {
            self.recover_ancestor(now, machine, &round, state, parts, fx);
        }
        fx.log(
            now,
            Logged::TipRoundEnded {
                machine: id,
                commit: round.commit,
                passed,
            },
        );
        self.start_idle(now, state, parts, fx);
    }

    /// The newest commit every tip platform has reached in `by`, when all have one.
    fn everywhere(&self, by: &BTreeMap<String, CommitId>) -> Option<CommitId> {
        let platforms: BTreeSet<&String> = self.machines.iter().map(|m| &m.platform).collect();
        platforms
            .into_iter()
            .map(|p| by.get(p).copied())
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .min()
    }

    fn pass_green(
        &mut self,
        now: SimTime,
        machine: usize,
        commit: CommitId,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let platform = self.machines[machine].platform.clone();
        let entry = self.green.entry(platform).or_insert(commit);
        *entry = (*entry).max(commit);
        if let Some(target) = self.everywhere(&self.green)
            && state.green.is_none_or(|g| g < target)
        {
            state.green = Some(target);
            fx.log(now, Logged::GreenMoved { commit: target });
        }
    }

    pub(super) fn pass_master(
        &mut self,
        now: SimTime,
        machine: usize,
        commit: CommitId,
        billions_before: f64,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let platform = self.machines[machine].platform.clone();
        let entry = self.passed.entry(platform).or_insert(commit);
        *entry = (*entry).max(commit);
        let Some(target) = self.everywhere(&self.passed) else {
            return;
        };
        if state.master.is_some_and(|m| m >= target) {
            return;
        }
        let oldest = state.master.map_or(0, |m| m.0 as usize + 1);
        let waited = state
            .staging
            .get(oldest)
            .map_or(0.0, |c| now.secs_since(c.at));
        state.master = Some(target);
        fx.log(
            now,
            Logged::MasterMoved {
                commit: target,
                pre_master_s: waited,
                billions_before,
            },
        );
    }
}
