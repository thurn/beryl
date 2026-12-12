//! Finding the landing that made a check fail, and reporting the regression (see "Finding the
//! culprit" and "Regression tickets" in `docs/ignite.md`).
//!
//! - The candidates are the landings since the last verified commit that changed any of the
//!   check's inputs. A commit no landing recorded is a landing of its own.
//! - One candidate is the culprit, with nothing run. Several are narrowed by running the check
//!   at commits between them, by bisection, for at most [`super::MAX_RUNS`] runs
//!   (`super::bisect`).
//! - The report says how the search ended ([`CulpritSearch`]): one candidate, narrowed to one,
//!   ended early with a range and why, or not run and why.
//! - A machine much slower than the fastest free machine with its system reports the failure
//!   without searching, and the hub gives the search to the faster machine, which runs it as a
//!   landing's historical search (`crate::land::attribution`).

use std::collections::{HashMap, HashSet};

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{FoundBy, IncompleteReason, LandingRegression, RegressionReport};
use ignite_core::tipround::CulpritSearch;
use ignite_core::traits::Result;

use super::bisect::{CulpritHint, Fresh, bisect_with_hint};
use super::revert::Handled;
use super::{Culprit, TipCheck, TipLanding, TipRun, TipVerifier, tail, touches};
use crate::server::Context;

/// Outcome of a culprit probe at an earlier commit. When a check's family listed cleanly there
/// without the check, the check did not exist yet (it was added by a later landing) and was not
/// failing, so treat it as passing rather than stopping bisection early.
fn probe_outcome(run: &TipRun) -> Outcome {
    if run.outcome == Outcome::Incomplete && run.reason == Some(IncompleteReason::NotListed) {
        Outcome::Pass
    } else {
        run.outcome
    }
}

/// Outcome of probing `master` before searching across an older platform gap.
#[derive(Clone, Copy)]
enum MasterProbe {
    /// The check passed at `master`, so the culprit is in `master..tip` and may revert.
    Passed,
    /// The check already failed at `master`, so the culprit is in `gap_good..master`.
    Failed,
    /// The probe was incomplete or missing, so keep searching `gap_good..tip`.
    Unknown,
}

/// Records the narrowed range and its ticket when the search found a single landing.
pub(crate) fn with_culprit(
    mut report: RegressionReport,
    culprit: Result<Option<Culprit>>,
) -> RegressionReport {
    let culprit = match culprit {
        Ok(Some(culprit)) => culprit,
        Ok(None) => {
            report.search = Some(CulpritSearch::NotRun {
                why: "no landing with commits lies between the commits".to_owned(),
            });
            return report;
        }
        Err(error) => {
            eprintln!("ignite: no culprit found for {}: {error}", report.check);
            report.search = Some(CulpritSearch::NotRun {
                why: format!("the landings could not be read: {error}"),
            });
            return report;
        }
    };
    report.first_bad = culprit.first_bad;
    report.last_good = culprit.last_good;
    report.search = Some(culprit.search);
    if let Some(why) = culprit.unconfirmed {
        report.output = format!(
            "The check was not confirmed to pass at the last good commit, because {why}.\n\n{}",
            report.output
        );
    }
    if let [landing] = culprit.suspects.as_slice() {
        report.caused_by.clone_from(&landing.ticket);
    } else {
        report.suspects = culprit
            .suspects
            .into_iter()
            .filter_map(|l| l.ticket)
            .collect();
    }
    report
}

/// One failing check handed to [`TipVerifier::blame_failed`].
pub(super) struct BlameEntry<'a> {
    pub check: &'a TipCheck,
    pub prior: Option<&'a Commit>,
    pub output: Option<&'a str>,
    pub allow_revert: bool,
    /// The revert is allowed only because a landing in the range was replayed over landings
    /// that changed what the check reads (see `replayed`), so only such a culprit is reverted.
    pub replayed_only: bool,
}

/// Outcome of blaming a round's failing checks.
pub(super) struct BlameSummary {
    pub culprits: HashSet<Commit>,
    pub complete: bool,
    /// A culprit was attributed to one landing and no search ended with an unresolved range.
    pub bounded: bool,
    /// The failures reported as regressions whose search named a single landing.
    pub named: Vec<Blamed>,
}

/// A failure of a check in `family` on `platform` that was reported against one `landing`.
pub(super) struct Blamed {
    pub family: String,
    pub platform: Option<ignite_core::config::Os>,
    pub landing: TipLanding,
}

/// A check's resolved search bounds after checking `newest` and `master`.
struct BlamePlan<'a> {
    entry: &'a BlameEntry<'a>,
    good: &'a Commit,
    search_bad: &'a Commit,
    allow_revert: bool,
}

impl TipVerifier {
    /// Runs `checks` at `at` for a culprit search, a revert or a revert's build checks, on the
    /// tip reserve (`Reserve::TipRound`). These runs happen inside the tip loop, so the
    /// machine starts no newer round until they finish, and a revert they lead to is what moves
    /// `master` past a failure. Without the reserve they waited in the `tip` class behind every
    /// landing's and agent's request for cores and shared resources. On 2026-11-26 jarvis, the
    /// only Mac running `client-frame-counts`, searched for the culprit of a failure at tip
    /// `fe6c757`, and one probe waited 1,534 s for the `bench-vm` resource while five landing
    /// checks took turns with it. The newer tip's macOS checks waited for the search, and
    /// `master` stood still for over an hour.
    pub(super) fn probe(
        &self,
        ctx: &Context,
        at: &Commit,
        checks: &[CheckName],
        rerun: bool,
    ) -> Vec<TipRun> {
        self.work.run(ctx, at, checks, rerun, true)
    }

    /// The landing between `good` and `bad` that made `check` fail, or the range of landings a
    /// search that ran out of runs ended with. `None` when no commit lies between them.
    pub fn find_culprit(
        &self,
        ctx: &Context,
        check: &TipCheck,
        good: &Commit,
        bad: &Commit,
    ) -> Result<Option<Culprit>> {
        let landings = self.work.landings(ctx, good, bad)?;
        Ok(bisect_with_hint(
            &landings,
            &check.inputs,
            good,
            None,
            |at, fresh| {
                self.probe(
                    ctx,
                    at,
                    std::slice::from_ref(&check.check),
                    fresh == Fresh::Uncached,
                )
                    .into_iter()
                    .find(|run| run.check == check.check)
                    .map(|run| probe_outcome(&run))
            },
        ))
    }

    /// Probes `newest` once for all checks whose inputs changed in `tip..newest`, returning the
    /// subset that passed there. Batching avoids checking out and rebuilding the tree once per
    /// failing check when a regression breaks many checks in the same family.
    fn repaired_at_newest(
        &self,
        ctx: &Context,
        tip: &Commit,
        entries: &[&BlameEntry<'_>],
    ) -> Result<HashSet<CheckName>> {
        let newest = ctx
            .git
            .tip(&ctx.config.repository.staging)
            .unwrap_or_else(|_| tip.clone());
        if newest == *tip {
            return Ok(HashSet::new());
        }
        let Ok(changed) = ctx.git.changed(tip, &newest) else {
            return Ok(HashSet::new());
        };
        let names: Vec<CheckName> = entries
            .iter()
            .filter(|entry| touches(&changed, &entry.check.inputs))
            .map(|entry| entry.check.check.clone())
            .collect();
        if names.is_empty() {
            return Ok(HashSet::new());
        }
        let runs = self.probe(ctx, &newest, &names, false);
        super::round::require_running()?;
        let repaired: HashSet<CheckName> = runs
            .into_iter()
            .filter(|run| matches!(run.outcome, Outcome::Pass | Outcome::Flaky))
            .map(|run| run.check)
            .collect();
        if !repaired.is_empty() {
            super::candidate::advance_to_best_effort(ctx, &newest);
            for entry in entries {
                if repaired.contains(&entry.check.check) {
                    eprintln!(
                        "ignite: {} fails at {tip}, but passes at {newest}; not reporting",
                        entry.check.check
                    );
                }
            }
        }
        Ok(repaired)
    }

    /// Probes `master` once for all checks whose platform-gap `prior` predates `master`.
    fn probe_master_batch(
        &self,
        ctx: &Context,
        master: &Commit,
        tip: &Commit,
        entries: &[&BlameEntry<'_>],
    ) -> Result<HashMap<CheckName, MasterProbe>> {
        if master == tip {
            return Ok(HashMap::new());
        }
        let names: Vec<CheckName> = entries
            .iter()
            .filter(|entry| entry.prior.is_some_and(|good| good != master))
            .map(|entry| entry.check.check.clone())
            .collect();
        if names.is_empty() {
            return Ok(HashMap::new());
        }
        let runs = self.probe(ctx, master, &names, false);
        super::round::require_running()?;
        let mut outcomes = HashMap::with_capacity(names.len());
        for run in runs {
            let probe = match probe_outcome(&run) {
                Outcome::Pass | Outcome::Flaky => MasterProbe::Passed,
                Outcome::Fail => MasterProbe::Failed,
                Outcome::Incomplete => MasterProbe::Unknown,
            };
            outcomes.insert(run.check, probe);
        }
        Ok(outcomes)
    }

    fn plan_blame<'a>(
        &self,
        ctx: &Context,
        master: &'a Commit,
        tip: &'a Commit,
        open: &HashSet<CheckName>,
        entries: &'a [BlameEntry<'a>],
    ) -> Result<Vec<BlamePlan<'a>>> {
        let already_reported =
            |check: &TipCheck| self.reported.contains(&check.key) || open.contains(&check.check);
        let active: Vec<&BlameEntry<'_>> = entries
            .iter()
            .filter(|entry| {
                entry.check.runnable
                    && !(already_reported(entry.check)
                        && (entry.check.is_build() || !entry.allow_revert))
            })
            .collect();
        if active.is_empty() {
            return Ok(Vec::new());
        }
        let repaired = self.repaired_at_newest(ctx, tip, &active)?;
        let active: Vec<&BlameEntry<'_>> = active
            .into_iter()
            .filter(|entry| !repaired.contains(&entry.check.check))
            .collect();
        if active.is_empty() {
            return Ok(Vec::new());
        }
        let master_probes = self.probe_master_batch(ctx, master, tip, &active)?;
        Ok(active
            .into_iter()
            .filter_map(|entry| {
                let (good, search_bad, allow_revert) = if let Some(gap_good) =
                    entry.prior.filter(|good| *good != master)
                    && master != tip
                {
                    match master_probes
                        .get(&entry.check.check)
                        .copied()
                        .unwrap_or(MasterProbe::Unknown)
                    {
                        MasterProbe::Passed => (master, tip, entry.allow_revert),
                        MasterProbe::Failed => (gap_good, master, false),
                        MasterProbe::Unknown => (gap_good, tip, false),
                    }
                } else {
                    let at_or_no_gap = entry.prior.is_none_or(|good| good == master);
                    (
                        entry.prior.unwrap_or(master),
                        tip,
                        at_or_no_gap && entry.allow_revert,
                    )
                };
                if already_reported(entry.check) && (entry.check.is_build() || !allow_revert) {
                    return None;
                }
                Some(BlamePlan {
                    entry,
                    good,
                    search_bad,
                    allow_revert,
                })
            })
            .collect())
    }

    fn bisect_plan(
        &self,
        ctx: &Context,
        plans: &[BlamePlan<'_>],
        idx: usize,
        hint: Option<&CulpritHint>,
        probe_cache: &mut HashMap<(Commit, CheckName), (Option<Outcome>, Fresh)>,
        landings_cache: &mut HashMap<(Commit, Commit), Vec<TipLanding>>,
    ) -> Result<Option<Culprit>> {
        let plan = &plans[idx];
        let check = plan.entry.check;
        let range = (plan.good.clone(), plan.search_bad.clone());
        if !landings_cache.contains_key(&range) {
            let found = self.work.landings(ctx, plan.good, plan.search_bad)?;
            landings_cache.insert(range.clone(), found);
        }
        let landings = &landings_cache[&range];
        Ok(bisect_with_hint(
            landings,
            &check.inputs,
            plan.good,
            hint,
            |at, fresh| {
                // A result from an uncached run answers either kind of probe. A cached probe's
                // result answers only a cached probe.
                let answers = |entry: &(Option<Outcome>, Fresh)| {
                    fresh == Fresh::Cached || entry.1 == Fresh::Uncached
                };
                let key = (at.clone(), check.check.clone());
                if let Some(entry) = probe_cache.get(&key).filter(|entry| answers(entry)) {
                    return entry.0;
                }
                let batch: Vec<CheckName> = plans[idx..]
                    .iter()
                    .filter(|other| {
                        other.entry.check.family == check.family
                            && other.good == plan.good
                            && other.search_bad == plan.search_bad
                            && !probe_cache
                                .get(&(at.clone(), other.entry.check.check.clone()))
                                .is_some_and(&answers)
                    })
                    .map(|other| other.entry.check.check.clone())
                    .collect();
                let runs = self.probe(ctx, at, &batch, fresh == Fresh::Uncached);
                let mut by_name: HashMap<CheckName, Outcome> = runs
                    .into_iter()
                    .map(|run| {
                        let outcome = probe_outcome(&run);
                        (run.check, outcome)
                    })
                    .collect();
                for name in batch {
                    let outcome = by_name.remove(&name);
                    probe_cache.insert((at.clone(), name), (outcome, fresh));
                }
                probe_cache.get(&key).and_then(|entry| entry.0)
            },
        ))
    }

    fn report_blamed(
        &mut self,
        ctx: &Context,
        tip: &Commit,
        plan: &BlamePlan<'_>,
        culprit: Result<Option<Culprit>>,
        reported: bool,
        open: &mut HashSet<CheckName>,
    ) -> Result<bool> {
        let check = plan.entry.check;
        let mut note = None;
        // A revert allowed only for a replayed landing needs the culprit to be one.
        let why = match &culprit {
            Ok(Some(found)) if plan.entry.replayed_only => self.replay_reason(ctx, check, found),
            _ => None,
        };
        if plan.allow_revert
            && let Ok(Some(found)) = &culprit
            && (why.is_some() || !plan.entry.replayed_only)
        {
            match self.try_revert(ctx, tip, check, found, plan.entry.output, why.as_deref()) {
                Handled::Reverted => {
                    self.reported.insert(check.key.clone());
                    return Ok(true);
                }
                Handled::NextRound if self.deferred.insert(check.check.clone()) => {
                    return Ok(true);
                }
                Handled::PreflightBlocked(text) => note = Some(text),
                Handled::NextRound | Handled::Report => {}
            }
        }
        super::round::require_running()?;
        if reported && note.is_none() {
            return Ok(true);
        }
        let report = self.unsearched_report(tip, plan, note);
        match ctx.hub.regression(&with_culprit(report, culprit)) {
            Ok(_) => {
                self.reported.insert(check.key.clone());
                open.insert(check.check.clone());
                Ok(true)
            }
            Err(error) => {
                eprintln!(
                    "ignite: regression of {} not reported: {error}",
                    check.check
                );
                Ok(false)
            }
        }
    }

    /// The report of `plan`'s failure over its whole search range, before any search.
    fn unsearched_report(
        &self,
        tip: &Commit,
        plan: &BlamePlan<'_>,
        note: Option<String>,
    ) -> RegressionReport {
        let check = plan.entry.check;
        let output = plan
            .entry
            .output
            .map(|o| tail(o, &self.own_outputs))
            .unwrap_or_default();
        RegressionReport {
            check: check.check.clone(),
            first_bad: plan.search_bad.clone(),
            last_good: plan.good.clone(),
            caused_by: None,
            output: match note {
                Some(note) => format!("{note}\n\n{output}"),
                None => output,
            },
            suspects: Vec::new(),
            platform: check.key.platform,
            search: None,
            found_by: FoundBy::TipVerification,
            detected_at: Some(tip.clone()),
        }
    }

    /// Reports `plan`'s failure without searching when the hub names a much faster machine to
    /// search instead (see "Finding the culprit" in `docs/ignite.md`). Returns whether it did.
    /// A search that may end in a revert stays here, because only this round can revert.
    fn hand_off(
        &mut self,
        ctx: &Context,
        tip: &Commit,
        plan: &BlamePlan<'_>,
        open: &mut HashSet<CheckName>,
    ) -> bool {
        let check = plan.entry.check;
        if plan.allow_revert {
            return false;
        }
        let searcher = match ctx.hub.culprit_searcher(&check.check) {
            Ok(Some(searcher)) => searcher,
            Ok(None) => return false,
            Err(error) => {
                eprintln!("ignite: no searcher named for {}: {error}", check.check);
                return false;
            }
        };
        let mut report = self.unsearched_report(tip, plan, None);
        report.search = Some(CulpritSearch::NotRun {
            why: searcher.why(),
        });
        let failure = LandingRegression {
            report,
            inputs: check.inputs.to_vec(),
            input_hash: None,
        };
        match ctx.hub.handoff_regression(&failure) {
            Ok(_) => {
                self.reported.insert(check.key.clone());
                open.insert(check.check.clone());
                true
            }
            Err(error) => {
                eprintln!(
                    "ignite: search for {} not handed to {}: {error}",
                    check.check, searcher.machine
                );
                false
            }
        }
    }

    /// Finds culprits for a round's failing checks, reports regressions, and reverts eligible
    /// landings.
    ///
    /// - Checks already open as regressions on the hub (or reported locally) are skipped when
    ///   they cannot be reverted, so a second machine or a newer tip with a changed input hash
    ///   does not re-bisect an already-filed regression.
    /// - Probes at `newest`, `master`, and each bisection commit run all co-failing checks of
    ///   the same family and search range together in one checkout and build, reusing the cached
    ///   outcomes for the remaining checks in the round.
    pub(super) fn blame_failed(
        &mut self,
        ctx: &Context,
        master: &Commit,
        tip: &Commit,
        open_regressions: &HashSet<CheckName>,
        entries: &[BlameEntry<'_>],
        save_after_each: bool,
    ) -> Result<BlameSummary> {
        super::round::require_running()?;
        let mut open = open_regressions.clone();
        if let Ok(current) = ctx.hub.open_regressions() {
            open.extend(current.into_iter().map(|regression| regression.check));
        }
        let plans = self.plan_blame(ctx, master, tip, &open, entries)?;
        let mut culprits = HashSet::new();
        let mut complete = true;
        let mut bounded = true;
        let mut named = Vec::new();
        let mut hint = None;
        let mut probe_cache = HashMap::new();
        let mut landings_cache = HashMap::new();
        for (idx, plan) in plans.iter().enumerate() {
            let check = plan.entry.check;
            let reported = self.reported.contains(&check.key) || open.contains(&check.check);
            if reported && (check.is_build() || !plan.allow_revert) {
                continue;
            }
            if self.hand_off(ctx, tip, plan, &mut open) {
                bounded = false;
                if save_after_each {
                    self.save(ctx);
                }
                continue;
            }
            let culprit = self.bisect_plan(
                ctx,
                &plans,
                idx,
                hint.as_ref(),
                &mut probe_cache,
                &mut landings_cache,
            );
            super::round::require_running()?;
            if let Ok(Some(found)) = &culprit {
                if found.suspects.len() == 1 {
                    hint = Some(CulpritHint {
                        first_bad: found.first_bad.clone(),
                    });
                }
                // The last suspect in the narrowed range is known to fail by its end. Promotion
                // must stop before that landing, including when the search ended with one suspect.
                if let Some(cutoff) = found.suspects.last().and_then(|s| s.commits.first()) {
                    culprits.insert(cutoff.clone());
                }
            }
            let single = match &culprit {
                Ok(Some(found)) if found.suspects.len() == 1 => found.suspects.first().cloned(),
                _ => None,
            };
            bounded &= single.is_some();
            complete &= self.report_blamed(ctx, tip, plan, culprit, reported, &mut open)?;
            // A reverted culprit takes its other failures with it, so only a reported one counts.
            if let Some(landing) = single.filter(|_| open.contains(&check.check)) {
                named.push(Blamed {
                    family: check.family.clone(),
                    platform: check.key.platform,
                    landing,
                });
            }
            super::round::require_running()?;
            if save_after_each {
                self.save(ctx);
            }
        }
        Ok(BlameSummary {
            bounded: bounded && !culprits.is_empty(),
            culprits,
            complete,
            named,
        })
    }
}
