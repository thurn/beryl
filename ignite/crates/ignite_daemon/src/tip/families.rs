//! Running a round's checks: each family's batches from one listing, several families at once.
//!
//! A family's batches are cut from every check of the family this platform lists at the tip,
//! not only those this machine still has to run, with the costs the hub fixed for the tip
//! ([`ignite_core::tipround`]). Checks the hub switched off as flaky and checks another family
//! covers are cut over too, so a check switched off partway through a round does not shift
//! the batches of a machine that listed the family after it. So every machine cuts the same
//! batches, and a batch number names the same checks on each, however many of them another
//! machine has run meanwhile. A batch is then run for the checks in it that still need a run
//! here, and one with none is not claimed.
//!
//! The batches are claimed from the hub one at a time, right before each runs, so two machines
//! never run the same batch and a claim never lapses while its batch waits. While a batch runs,
//! the round claims it again every [`RENEW_EVERY`], which renews the claim, so a batch that runs
//! longer than the hub's claim (15 minutes) is not taken by another machine meanwhile. The round
//! runs in a verb process of its own (see `round`), so its claims are renewed across a restart
//! of the daemon too. Families run on up to [`TipWork::parallel`] threads in the same landing
//! tree for each phase. The build manager can share a product only within a tree. Every command
//! asks the scheduler for its cores in the `tip` class, so a busy machine runs fewer at once.
//!
//! Before a family's thread leases a tree for it, the round asks the hub which of the family's
//! checks to run here still need a run: no other machine holds their batch's claim or has
//! stored their result (`Round::left_elsewhere`). Leasing a tree for a family lists it, and
//! listing builds its products. A slow machine used to build a family for many minutes and then
//! find that faster machines had claimed every batch meanwhile, so it ran nothing. A family with
//! none left is skipped and counted as left to other machines ([`Elsewhere`]), not as unrun; it
//! stores no verdict, so a later round still runs the checks if those claims lapse. A hub that
//! cannot answer leaves the family to run, so a failed lookup never loses a check.
//!
//! The lookup alone was not enough: a family whose products took 10 to 58 minutes to build was
//! still unclaimed when it was looked up, and claimed by faster machines by the time the build
//! finished. So the family's thread also claims its first batch it can get before leasing the
//! tree, and the renewer holds that claim through the build. A family whose every batch another
//! machine already holds is not built and is counted in [`Elsewhere`] too.
//!
//! A required failure before `master` moves stops the round from starting other families and
//! stops their batches, but the family that failed runs its remaining batches. The checks of
//! one family read mostly the same inputs, so a landing that breaks one of them often breaks
//! many. On 2026-11-28 a landing of phone layout changes broke some 15 `client-interface`
//! checks. The round that found the first of them stopped its family at that batch, and each
//! later round confirmed the known failures and ran nothing else. The other broken checks were
//! found one or two at a time, each after the fix for the last had landed, from 03:40 to 07:50,
//! and `master` did not move for more than six hours. Finishing the failing family costs a few
//! minutes of a round that cannot promote, and its verdict and culprit search then cover every
//! check that landing broke in the family at once. While `master` is held back, a failure stops
//! no family at all (see `held`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ignite_core::config::Os;
use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::hub::{
    ResultKey, TipCheckFailures, TipClaim, TipUnclaimed, TipUnclaimedBatch,
};
use ignite_core::time::Timestamp;
use ignite_core::tipround::{self, TipCosts, TipCostsRequest};
use ignite_core::traits::Result;

use super::{BatchTarget, BatchTree, Listed, TipCheck, TipRun, TipVerifier, candidate};
use crate::checks::BatchCallbacks;
use crate::server::Context;

/// How often a running batch's claim is renewed: a third of the hub's claim
/// ([`ignite_store::hub::tips::CLAIM_SECONDS`]), so two renewals can fail before it lapses.
pub const RENEW_EVERY: Duration = Duration::from_secs(300);

/// How long [`RunPhase::Owed`] runs overdue families past a newer `staging` tip before yielding
/// to it, once at least one batch has finished. Long enough for each round to make steady
/// forward progress on large overdue families (whose results are cached by content hash across
/// rounds), and short enough that an overdue family with tens of thousands of checks cannot
/// pin a verifier on an already-promoted commit and stall `master` for hours.
pub(super) const OWED_SLICE_S: f64 = 15.0 * 60.0;

/// One family's batches, in the order every machine cuts them.
pub(super) type FamilyBatches = (String, Vec<(u32, Vec<CheckName>)>);

/// The checks a round skipped, by family, because when it came to their family every one of
/// them was claimed or answered by another machine (see the module documentation).
pub(super) type Elsewhere = BTreeMap<String, Vec<CheckName>>;

/// What [`TipVerifier::run_families`] returns: the newer tip that ended the round, if one did,
/// the runs, and the checks left to other machines.
pub(super) type FamilyRuns = (Option<Commit>, Vec<TipRun>, Elsewhere);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the verifier knows about a family's checks when it runs them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RunPhase {
    Build,
    BeforeMaster,
    AfterMaster,
    /// A failed round's run of the checks past the budget that its culprit may have broken
    /// (see `sweep`). It yields between batches when the shared candidate changes or
    /// `master` advances to the tip.
    Sweep,
    /// After `master` moves, the checks of families a platform has owed for a day (see
    /// [`ignite_core::tipround::OWED_LIMIT_S`]). Like [`RunPhase::AfterMaster`], except that it
    /// ignores a newer `staging` tip until at least one batch has finished and [`OWED_SLICE_S`]
    /// has elapsed: otherwise families too expensive for the tip budget are cut short by every
    /// landing and never verified, while an unbounded run can pin a verifier for hours and
    /// stall `master`.
    Owed,
    /// A release candidate run (see `crate::candidate`): every check of the commit that has no
    /// stored result, with nothing to promote. No newer tip ends it and no failure stops it, so
    /// every family runs to the end.
    Candidate,
}

impl RunPhase {
    /// Whether the phase runs nothing that `master` waits for, so a failure stops no other
    /// family and nothing draws on the tip reserve.
    fn after_master(self) -> bool {
        matches!(
            self,
            Self::AfterMaster | Self::Owed | Self::Sweep | Self::Candidate
        )
    }
}

/// What the threads of one round share.
struct Round<'a> {
    verifier: &'a TipVerifier,
    ctx: &'a Context,
    tip: &'a Commit,
    /// Whether `master` is already at `tip`, so that the round runs only checks past the tip
    /// budget. Such a round yields to a newer `staging` tip before any family or batch, even
    /// with work under way: the next round is what moves `master` now, and the checks left
    /// over are in the next tip's set.
    after_master: bool,
    /// What the round runs its checks for. A [`RunPhase::Sweep`] runs after its required
    /// failure was reported.
    phase: RunPhase,
    /// When this phase started, used to bound [`RunPhase::Owed`] when a newer `staging` tip waits.
    started: Timestamp,
    /// Set once at least one batch or family has finished, so [`RunPhase::Owed`] always makes
    /// forward progress before yielding to a newer `staging` tip.
    owed_progressed: AtomicBool,
    /// Claim names for checks scoped to an OS or to an individual verifier.
    claim_scopes: BTreeMap<&'a str, (Os, bool)>,
    /// The result key of each check to run, which the hub looks up for a stored result.
    keys: HashMap<&'a CheckName, &'a ResultKey>,
    queue: Mutex<VecDeque<FamilyBatches>>,
    families: Vec<String>,
    /// Claimed families at one commit share the lease, including when they build concurrently.
    tree: OnceLock<Result<Option<BatchTree>>>,
    /// The commit that ended the round, or the error reading `staging` after promotion.
    ended: Mutex<Option<Result<Commit>>>,
    /// Set once a required check fails before `master` moves, so no worker starts another
    /// family on a tip that can no longer promote.
    failed_required: AtomicBool,
    /// The families with a required failure, which still run their remaining batches, and the
    /// stop flag of each family under way, raised for the others at the first failure.
    failing: Mutex<Failing>,
    runs: Mutex<Vec<TipRun>>,
    elsewhere: Mutex<Elsewhere>,
    /// The batch each family is running under a claim, which the renewer claims again.
    held: Mutex<BTreeMap<String, u32>>,
}

/// Which families of a round have failed a required check, and each running family's stop flag.
#[derive(Default)]
struct Failing {
    families: HashSet<String>,
    stops: HashMap<String, Arc<AtomicBool>>,
}

impl Round<'_> {
    fn run_workers(&self, failed: &(impl Fn(&str, &[ResultKey]) + Sync)) {
        // Each family's thread works for the round's activity, so its builds run in the `tip`
        // class and `ignite status` shows which family it is on.
        let activity = crate::steps::current();
        let done = AtomicBool::new(false);
        thread::scope(|scope| {
            let workers: Vec<_> = (0..self.verifier.work.parallel().max(1))
                .map(|_| {
                    scope.spawn(|| {
                        let _entered = activity.as_ref().map(crate::steps::Activity::enter);
                        while let Some((family, batches)) = self.next() {
                            if self.left_elsewhere(&family, &batches) {
                                continue;
                            }
                            crate::steps::step(format!("verifying family {family}"));
                            let runs = self.run_family(&family, &batches, failed);
                            lock(&self.held).remove(&family);
                            if !runs.is_empty() {
                                self.owed_progressed.store(true, Ordering::SeqCst);
                            }
                            lock(&self.runs).extend(runs);
                        }
                    })
                })
                .collect();
            scope.spawn(|| self.renew_until(&done, self.verifier.renew_every));
            let mut panicked = None;
            for worker in workers {
                if let Err(panic) = worker.join() {
                    panicked.get_or_insert(panic);
                }
            }
            done.store(true, Ordering::SeqCst);
            if let Some(panic) = panicked {
                std::panic::resume_unwind(panic);
            }
        });
    }

    /// The next family to run, or `None` when none is left or the round should stop.
    fn next(&self) -> Option<FamilyBatches> {
        let next = lock(&self.queue).pop_front()?;
        (!self.should_stop()).then_some(next)
    }

    /// Records a required failure in `family`: no other family starts, and the batches of the
    /// families under way stop, except those of a family that failed itself.
    fn fail_family(&self, family: &str) {
        let mut failing = lock(&self.failing);
        failing.families.insert(family.to_owned());
        self.failed_required.store(true, Ordering::SeqCst);
        let Failing { families, stops } = &*failing;
        for (other, stop) in stops {
            if !families.contains(other) {
                stop.store(true, Ordering::SeqCst);
            }
        }
    }

    /// The flag that stops `family`'s batches, raised already when another family has failed.
    fn family_stop(&self, family: &str) -> Arc<AtomicBool> {
        let mut failing = lock(&self.failing);
        let raised =
            self.failed_required.load(Ordering::SeqCst) && !failing.families.contains(family);
        Arc::clone(
            failing
                .stops
                .entry(family.to_owned())
                .or_insert_with(|| Arc::new(AtomicBool::new(raised))),
        )
    }

    /// Whether `family` should start no further batch: the round should stop, unless its only
    /// reason is a failure in this family, whose remaining batches still run.
    fn should_stop_batches(&self, family: &str) -> bool {
        if self.failed_required.load(Ordering::SeqCst)
            && !lock(&self.failing).families.contains(family)
        {
            return true;
        }
        self.should_stop_except_failure()
    }

    /// Before promotion, landings can keep advancing `staging` while both verifiers work
    /// on the same candidate, and a newer candidate ends the round once `master` reaches its
    /// tip, a revert replaces it, upkeep has frozen landings, or the grace window expires
    /// (see `candidate::ends_checks`).
    /// After promotion, a newer `staging` tip can use these trees.
    fn should_stop(&self) -> bool {
        self.failed_required.load(Ordering::SeqCst) || self.should_stop_except_failure()
    }

    /// Whether [`RunPhase::Owed`] has finished at least one batch and reached its per-round
    /// slice cap, so it may now yield to a newer `staging` tip.
    fn owed_cap_reached(&self) -> bool {
        self.owed_progressed.load(Ordering::SeqCst)
            && self.ctx.clock.now().seconds_since(self.started) >= OWED_SLICE_S
    }

    /// [`Round::should_stop`] without a required failure as a reason.
    fn should_stop_except_failure(&self) -> bool {
        if crate::steps::stop_requested()
            || self.verifier.machine_is_off()
            || lock(&self.ended).is_some()
        {
            return true;
        }
        let ended = if self.phase == RunPhase::Candidate
            || (self.phase == RunPhase::Owed && !self.owed_cap_reached())
        {
            None
        } else if self.phase == RunPhase::Sweep {
            // `master` reaches the tip only by moving from where the round found it.
            super::round::master_reached(self.ctx, self.tip)
                .filter(|master| self.verifier.master_at_start.as_ref() != Some(master))
                .or_else(|| candidate::replacement(self.ctx, self.tip))
                .map(Ok)
        } else if self.after_master {
            match self.ctx.git.tip(&self.ctx.config.repository.staging) {
                Ok(newest) if newest == *self.tip => None,
                other => Some(other),
            }
        } else {
            candidate::ends_checks(self.ctx, self.tip, &self.verifier.replacement_grace).map(Ok)
        };
        let mut state = lock(&self.ended);
        if state.is_none() {
            *state = ended;
        }
        state.is_some()
    }

    /// Claims and runs `family`'s batches, reporting each batch's failures to `failed`. Before
    /// `master` moves, their builds and commands may draw on the tip reserve.
    ///
    /// The first batch is claimed before the family's tree is leased, because leasing it lists
    /// the family and listing builds its products, which on a slow machine takes up to an hour.
    /// The renewer holds that claim while the products build, so faster machines cannot claim
    /// every batch meanwhile and leave this machine with nothing to run after the build. When
    /// every batch is refused, nothing is built (see [`Round::claim_first`]).
    fn run_family(
        &self,
        family: &str,
        batches: &[(u32, Vec<CheckName>)],
        failed: &dyn Fn(&str, &[ResultKey]),
    ) -> Vec<TipRun> {
        let Some(first) = self.claim_first(family, batches) else {
            return Vec::new();
        };
        // Batches before the first granted one were refused, as `run_batches` would refuse them.
        let batches = &batches[first..];
        let granted = Mutex::new(Some(batches[0].0));
        let claim = |batch: u32| {
            // The batch claimed before the build runs under that claim, which the renewer kept,
            // unless the round should stop now that the build is done.
            if lock(&granted).take_if(|held| *held == batch).is_some() {
                if self.should_stop_batches(family) {
                    lock(&self.held).remove(family);
                    return false;
                }
                return true;
            }
            self.claim(family, batch)
        };
        let failed = |keys: &[ResultKey]| failed(family, keys);
        let stop = self.family_stop(family);
        let callbacks = BatchCallbacks {
            claim: &claim,
            failed: &failed,
            stop: Some(&stop),
        };
        let pre_move = !self.after_master;
        let work = &self.verifier.work;
        let tree = match self
            .tree
            .get_or_init(|| work.lease_batch_tree(self.ctx, self.tip, &self.families))
        {
            Ok(tree) => tree.as_ref().map(BatchTree::id),
            Err(error) => {
                return super::work::not_run(batches.iter().flat_map(|(_, names)| names), error);
            }
        };
        let target = BatchTarget {
            commit: self.tip,
            tree,
        };
        let (runs, _) = work.run_batches(self.ctx, target, family, batches, &callbacks, pre_move);
        runs
    }

    /// Claims the first of `batches` the hub grants and returns its index. Returns `None` when
    /// none is granted, and then records the family's checks in `elsewhere` if every batch was
    /// refused because another machine holds it. A batch the hub could not answer for leaves
    /// the checks unrun instead, so a later round runs them.
    fn claim_first(&self, family: &str, batches: &[(u32, Vec<CheckName>)]) -> Option<usize> {
        let mut all_held = true;
        // `Round::next` has just asked whether the round should stop, and the batch claimed here
        // asks again before it runs, so the round is not asked here as well.
        for (index, (batch, _)) in batches.iter().enumerate() {
            match self.try_ask(family, *batch) {
                Some(true) => {
                    lock(&self.held).insert(family.to_owned(), *batch);
                    return Some(index);
                }
                Some(false) => {}
                None => all_held = false,
            }
        }
        if all_held {
            let names: Vec<CheckName> = batches.iter().flat_map(|(_, n)| n.clone()).collect();
            let count = batches.len();
            eprintln!(
                "ignite: tip verification: {family} not built: other machines hold all {count} \
                 of its batches"
            );
            lock(&self.elsewhere)
                .entry(family.to_owned())
                .or_default()
                .extend(names);
        }
        None
    }

    /// Claims one batch from the hub. A claim the hub cannot answer is not granted, so the
    /// batch is left for a later round.
    fn claim(&self, family: &str, batch: u32) -> bool {
        // A family asks for its next batch once the last one has finished.
        lock(&self.held).remove(family);
        self.owed_progressed.store(true, Ordering::SeqCst);
        if self.should_stop_batches(family) {
            return false;
        }
        let granted = self.ask(family, batch);
        if granted {
            lock(&self.held).insert(family.to_owned(), batch);
        }
        granted
    }

    /// The name the hub keeps `family`'s claims under: scoped to an OS for checks keyed to one,
    /// and to this machine as well for checks whose results belong to the verifier.
    fn claim_name(&self, family: &str) -> String {
        match self.claim_scopes.get(family) {
            Some((os, true)) => format!("{family}@{os}@{}", self.ctx.machine),
            Some((os, false)) => format!("{family}@{os}"),
            None => family.to_owned(),
        }
    }

    /// Whether every check of `batches` is claimed or answered by another machine, so that this
    /// machine has nothing of `family` to run and need not build or list it. Records the checks
    /// in `elsewhere` when so. A hub that cannot answer leaves the family to run.
    fn left_elsewhere(&self, family: &str, batches: &[(u32, Vec<CheckName>)]) -> bool {
        let ask = TipUnclaimed {
            commit: self.tip.clone(),
            family: self.claim_name(family),
            machine: self.ctx.machine.clone(),
            batches: batches
                .iter()
                .map(|(batch, names)| TipUnclaimedBatch {
                    batch: *batch,
                    checks: names
                        .iter()
                        .filter_map(|name| self.keys.get(name).map(|key| (*key).clone()))
                        .collect(),
                })
                .collect(),
        };
        match self.ctx.hub.tip_unclaimed(&ask) {
            Ok(reply) if reply.checks.is_empty() => {
                let names: Vec<CheckName> = batches.iter().flat_map(|(_, n)| n.clone()).collect();
                eprintln!(
                    "ignite: tip verification: {family} not built: other machines hold or have \
                     answered all {} of its checks to run",
                    names.len()
                );
                lock(&self.elsewhere)
                    .entry(family.to_owned())
                    .or_default()
                    .extend(names);
                true
            }
            Ok(_) => false,
            Err(error) => {
                eprintln!(
                    "ignite: tip verification: building {family} without knowing whether other \
                     machines hold its checks: {error}"
                );
                false
            }
        }
    }

    /// Asks the hub for `batch` of `family`. The hub grants a batch this machine holds again,
    /// renewing its claim. A hub that cannot answer grants nothing.
    fn ask(&self, family: &str, batch: u32) -> bool {
        self.try_ask(family, batch).unwrap_or(false)
    }

    /// [`Round::ask`], or `None` when the hub cannot answer.
    fn try_ask(&self, family: &str, batch: u32) -> Option<bool> {
        let claim = TipClaim {
            commit: self.tip.clone(),
            family: self.claim_name(family),
            batch,
            machine: self.ctx.machine.clone(),
        };
        match self.ctx.hub.tip_claim(&claim) {
            Ok(reply) => Some(reply.granted),
            Err(error) => {
                eprintln!(
                    "ignite: tip verification: batch {batch} of {family} not claimed: {error}"
                );
                None
            }
        }
    }

    /// Claims every running batch again each `every`, until `done`.
    fn renew_until(&self, done: &AtomicBool, every: Duration) {
        let nap = every.min(Duration::from_millis(100));
        let mut last = Instant::now();
        while !done.load(Ordering::SeqCst) {
            thread::sleep(nap);
            if last.elapsed() < every {
                continue;
            }
            last = Instant::now();
            let held: Vec<(String, u32)> = lock(&self.held)
                .iter()
                .map(|(family, batch)| (family.clone(), *batch))
                .collect();
            for (family, batch) in held {
                if !self.ask(&family, batch) {
                    eprintln!(
                        "ignite: tip verification: the claim on batch {batch} of {family} was \
                         not renewed; another machine may run it too"
                    );
                }
            }
        }
    }
}

impl TipVerifier {
    /// Runs `to_run`, some of the tip's checks, at `tip` and returns the runs, in batches cut
    /// over the round's listing. Before `master` moves, a replacement selected by the hub ends
    /// the round at the next family or batch only once `master` has reached the tip.
    /// After `master` moves, a newer tip ends the round at the next family or batch
    /// whatever is under way. A family whose checks other machines all hold or have answered is
    /// skipped and returned in [`Elsewhere`].
    pub(super) fn run_families(
        &self,
        ctx: &Context,
        tip: &Commit,
        to_run: &[&TipCheck],
        phase: RunPhase,
    ) -> Result<FamilyRuns> {
        let after_master = phase.after_master();
        let costs = |family: &str| family_costs(ctx, tip, family);
        let mut queue = by_family(batches(
            &self.listed,
            to_run,
            &costs,
            &self.work.single_batch(),
        ));
        self.carried_first(&mut queue);
        let families = queue.iter().map(|(family, _)| family.clone()).collect();
        let round = Round {
            verifier: self,
            ctx,
            tip,
            after_master,
            phase,
            started: ctx.clock.now(),
            owed_progressed: AtomicBool::new(false),
            claim_scopes: claim_scopes(to_run),
            keys: to_run
                .iter()
                .map(|check| (&check.check, &check.key))
                .collect(),
            queue: Mutex::new(queue.into()),
            families,
            tree: OnceLock::new(),
            ended: Mutex::new(None),
            failed_required: AtomicBool::new(false),
            failing: Mutex::new(Failing::default()),
            runs: Mutex::new(Vec::new()),
            elsewhere: Mutex::new(BTreeMap::new()),
            held: Mutex::new(BTreeMap::new()),
        };
        // A build check may be covered by a family we have not listed yet. Only report a
        // failure early when the check is already known to be required for master.
        let possibly_covered = (phase == RunPhase::Build).then(|| self.work.covered_by());
        let required: HashSet<&ResultKey> = to_run
            .iter()
            .filter(|check| {
                !after_master
                    && !possibly_covered
                        .as_ref()
                        .is_some_and(|families| families.contains_key(&check.family))
            })
            .map(|check| &check.key)
            .collect();
        let failed = |family: &str, keys: &[ResultKey]| {
            let checks: Vec<_> = keys
                .iter()
                .filter(|key| required.contains(*key))
                .cloned()
                .collect();
            if !checks.is_empty() {
                if phase == RunPhase::BeforeMaster {
                    self.publish_failed(ctx, tip, checks.clone());
                    // While `master` is held back, every family runs to its end (see `held`).
                    if !self.held_back {
                        round.fail_family(family);
                    }
                }
                observe_failures(ctx, tip, checks);
            }
        };
        round.run_workers(&failed);
        super::round::require_running()?;
        self.require_machine_on()?;
        let superseded = round
            .ended
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .transpose()?;
        let runs = round
            .runs
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        let elsewhere = round
            .elsewhere
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        Ok((superseded, runs, elsewhere))
    }
}

/// [`observe_failures`] for the checks of `required` whose verdict failed on its exact key.
pub(super) fn observe_failed_verdicts<'a>(
    ctx: &Context,
    tip: &Commit,
    required: impl Iterator<Item = &'a TipCheck>,
    verdicts: &HashMap<ResultKey, TipRun>,
) {
    let keys = required
        .filter_map(|check| {
            let key = verdicts.get(&check.key)?.failure_key.as_ref()?;
            (key == &check.key).then(|| key.clone())
        })
        .collect();
    observe_failures(ctx, tip, keys);
}

/// Lets newer staging compete when a required check has an exact failed result.
pub(super) fn observe_failures(ctx: &Context, tip: &Commit, checks: Vec<ResultKey>) {
    if !checks.is_empty()
        && let Err(error) = ctx.hub.tip_check_failures(&TipCheckFailures {
            commit: tip.clone(),
            checks,
        })
    {
        eprintln!("ignite: required failures at {tip} not recorded: {error}");
    }
}

/// Claim names for checks scoped to an OS or to an individual verifier.
fn claim_scopes<'a>(to_run: &[&'a TipCheck]) -> BTreeMap<&'a str, (Os, bool)> {
    to_run
        .iter()
        .filter_map(|check| {
            Some((
                check.family.as_str(),
                (check.key.platform?, check.machine_relative),
            ))
        })
        .collect()
}

/// The batches grouped by family, keeping their order.
fn by_family(batches: Vec<(String, u32, Vec<CheckName>)>) -> Vec<FamilyBatches> {
    let mut families: Vec<FamilyBatches> = Vec::new();
    for (family, batch, names) in batches {
        match families.last_mut() {
            Some((previous, numbered)) if *previous == family => numbered.push((batch, names)),
            _ => families.push((family, vec![(batch, names)])),
        }
    }
    families
}

/// The costs a round at `tip` cuts `family` by, as the hub fixed them for the tip. A hub that
/// cannot answer leaves the family cut as one nobody has measured, which every machine in the
/// same position cuts alike.
fn family_costs(ctx: &Context, tip: &Commit, family: &str) -> TipCosts {
    let claim_seconds = ctx.config.tip.claim_seconds;
    let request = TipCostsRequest {
        commit: tip.clone(),
        family: family.to_owned(),
        claim_seconds,
    };
    ctx.hub.tip_costs(&request).unwrap_or_else(|error| {
        eprintln!("ignite: tip verification: no costs for {family}, cutting by count: {error}");
        TipCosts::unmeasured(claim_seconds)
    })
}

/// The checks to run, in claimable batches. Each family that has a check to run is cut from
/// all its checks in `listed`, sorted by name, with the costs `costs` gives for it, so every
/// machine cuts the same batches; each batch keeps only the checks in `to_run`, and a batch
/// left empty is dropped with its number. Families in `single_batch` keep all of their checks
/// in batch `0` without cutting by cost. Families with checks only this machine's platform
/// can run come first.
fn batches(
    listed: &[Listed],
    to_run: &[&TipCheck],
    costs: &dyn Fn(&str) -> TipCosts,
    single_batch: &BTreeSet<String>,
) -> Vec<(String, u32, Vec<CheckName>)> {
    let wanted: HashSet<&CheckName> = to_run.iter().map(|c| &c.check).collect();
    let working: HashSet<&str> = to_run.iter().map(|c| c.family.as_str()).collect();
    let mut families: BTreeMap<(bool, &str), Vec<CheckName>> = BTreeMap::new();
    for check in listed {
        if !working.contains(check.family.as_str()) {
            continue;
        }
        families
            .entry((check.portable, check.family.as_str()))
            .or_default()
            .push(check.check.clone());
    }
    let mut batches = Vec::new();
    for ((_, family), mut names) in families {
        names.sort();
        names.dedup();
        if single_batch.contains(family) {
            let run: Vec<CheckName> = names.into_iter().filter(|n| wanted.contains(n)).collect();
            if !run.is_empty() {
                batches.push((family.to_owned(), 0, run));
            }
            continue;
        }
        let family_costs = costs(family);
        for (index, cut) in tipround::cut(&names, &family_costs).into_iter().enumerate() {
            let batch = u32::try_from(index).unwrap_or(u32::MAX);
            let run: Vec<CheckName> = cut.into_iter().filter(|n| wanted.contains(n)).collect();
            if !run.is_empty() {
                batches.push((family.to_owned(), batch, run));
            }
        }
    }
    batches
}

#[cfg(test)]
mod tests {
    use ignite_core::ids::{CheckName, InputHash};
    use ignite_core::protocol::hub::ResultKey;
    use ignite_core::tipround::TipCosts;

    use super::*;
    use crate::tip::TipCheckKind;

    fn tip_check(name: &str) -> TipCheck {
        let check = CheckName::new(name).unwrap();
        let family = check.family().to_owned();
        let key = ResultKey {
            check: check.clone(),
            hash: InputHash::new("a".repeat(64)).unwrap(),
            platform: None,
        };
        TipCheck {
            check,
            family,
            key,
            inputs: Vec::new().into(),
            runnable: true,
            reuse: true,
            machine_relative: false,
            kind: TipCheckKind::Build,
        }
    }

    #[test]
    fn single_batch_keeps_all_family_checks_in_batch_zero_regardless_of_cost() {
        let checks: Vec<TipCheck> = ["lint:a", "lint:b", "lint:c", "lint:d"]
            .into_iter()
            .map(tip_check)
            .collect();
        let listed: Vec<Listed> = checks
            .iter()
            .map(|c| Listed {
                check: c.check.clone(),
                family: c.family.clone(),
                portable: true,
            })
            .collect();
        let to_run: Vec<&TipCheck> = checks.iter().collect();
        let high_costs = |_: &str| TipCosts {
            claim_seconds: 60.0,
            costs: checks.iter().map(|c| (c.check.to_string(), 60.0)).collect(),
        };

        let split = batches(&listed, &to_run, &high_costs, &BTreeSet::new());
        assert_eq!(split.len(), 4);

        let single = BTreeSet::from(["lint".to_owned()]);
        let merged = batches(&listed, &to_run, &high_costs, &single);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].0, "lint");
        assert_eq!(merged[0].1, 0);
        assert_eq!(merged[0].2.len(), 4);
    }
}
