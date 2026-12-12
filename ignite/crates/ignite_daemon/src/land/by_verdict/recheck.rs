//! Checks that run on an overlapping replay before it takes the push lease.

use std::collections::BTreeMap;

use serde_json::json;

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::traits::Error;

use super::super::base::NO_FREE_TREE;
use super::super::base::{ConfirmError, file_confirmed_failures};
use super::super::env::{CheckVerdict, GateTree};
use super::super::replies::retry_regression_filing;
use super::{Landing, Rebased, Stop, line, short, stopped};
use crate::checks::verbs::render;
use crate::checks::{Excused, RunOptions, UnfiledRegression};
use crate::server::{Context, error_reply};
use crate::steps;

pub(super) enum Checked {
    Ready(Vec<(String, String)>),
    Moved(Commit),
}

/// What a replay runs again before it is pushed.
pub(super) struct Recheck<'a> {
    /// `recheck_on_overlap`, when the ticket and the commits since its gated base change a
    /// common path.
    pub checks: &'a [CheckName],
    /// The families declared `builds = true` that the gate judged, when commits have landed
    /// since its base (`recheck_builds`). The gate compiled the change only on its base, so
    /// these say whether it still compiles with what landed since.
    pub families: &'a [String],
}

impl Recheck<'_> {
    pub(super) fn is_empty(&self) -> bool {
        self.checks.is_empty() && self.families.is_empty()
    }

    /// The configured checks, then every check of the families that the replay gave a verdict.
    fn judged(&self, replay: &[CheckVerdict]) -> Vec<CheckName> {
        let mut checks = self.checks.to_vec();
        for result in replay {
            if self.families.iter().any(|f| f == result.check.family())
                && !checks.contains(&result.check)
            {
                checks.push(result.check.clone());
            }
        }
        checks
    }

    /// The configured checks, then each family as `<family>:*`, for a replay that could not run.
    fn planned(&self) -> Vec<CheckName> {
        let families = self
            .families
            .iter()
            .filter_map(|family| CheckName::new(format!("{family}:*")).ok());
        self.checks.iter().cloned().chain(families).collect()
    }

    /// What the replay ran, for the `recheck` line: the configured checks by name and each
    /// family as a whole.
    fn describe(&self) -> String {
        self.checks
            .iter()
            .map(|check| check.as_str().to_owned())
            .chain(
                self.families
                    .iter()
                    .map(|family| format!("the {family} family")),
            )
            .collect::<Vec<_>>()
            .join(", ")
    }
}

struct ReplayRegressions {
    excused: Excused,
    unfiled: BTreeMap<CheckName, UnfiledRegression>,
}

/// How long a replay's recheck waits for a free landing tree before it gives up, and how often
/// it asks for one meanwhile.
///
/// The recheck ran in a landing tree leased at once, and when every landing tree was busy (two
/// on a machine, held by other landings' gates, tip rounds or prebuilds) it refused the landing
/// with "run ignite land again when a landing tree is free". In the three days to 2026-12-11 on
/// one machine, 81 of the 190 `ignite land` commands that landed nothing ended that way, and
/// one session ran `ignite land` 36 times in a row, each run rebasing and formatting again only
/// to find the trees still busy. A landing by verdict holds no landing tree of its own while it
/// rechecks (its gate runs in the ticket tree), so waiting here cannot deadlock two landings,
/// and the trees' holders free them within minutes. The landing waits as it waits for the
/// `staging` lease, and the bound only ends a wait on trees that something holds for good.
const TREE_WAIT_S: f64 = 30.0 * 60.0;
const TREE_POLL_S: f64 = 15.0;

impl Landing {
    /// Leases a landing tree at `commit` for `families`, waiting up to [`TREE_WAIT_S`] while
    /// every one is busy. `Err` when none came free in that time, the lease failed, or the
    /// landing was stopped.
    fn wait_for_tree(
        &self,
        holder: &str,
        commit: &Commit,
        families: &[String],
    ) -> Result<GateTree, Error> {
        let mut waited = 0.0;
        let mut waiting = None;
        loop {
            if let Some(tree) = self.lease_tree_for(holder, commit, families)? {
                return Ok(tree);
            }
            if steps::stop_requested() {
                return Err(Error::Conflict("the landing was stopped".to_owned()));
            }
            if waited >= TREE_WAIT_S {
                return Err(Error::Conflict(format!(
                    "{NO_FREE_TREE} after waiting {} minutes",
                    (TREE_WAIT_S / 60.0).round()
                )));
            }
            waiting.get_or_insert_with(|| steps::waiting("a free landing tree"));
            (self.pause)(TREE_POLL_S);
            waited += TREE_POLL_S;
        }
    }

    /// [`Landing::run_in_landing_tree`] in a tree from [`Landing::wait_for_tree`].
    fn run_waiting(
        &self,
        ctx: &Context,
        holder: &str,
        commit: &Commit,
        checks: &[CheckName],
        families: &[String],
        options: &RunOptions,
    ) -> Result<Vec<CheckVerdict>, Error> {
        let tree = self.wait_for_tree(holder, commit, families)?;
        Ok(self.run_in_landing_tree(ctx, &tree, commit, checks, families, options))
    }

    /// Runs `recheck` on the replayed commit. A confirmed failure, or a build that fails, is
    /// compared with the candidate's parent so a failure already on staging goes to its own
    /// ticket.
    pub(super) fn check_replay(
        &self,
        ctx: &Context,
        holder: &str,
        candidate: &Rebased,
        recheck: &Recheck<'_>,
        options: &RunOptions,
        switch_on: &[CheckName],
    ) -> Result<Checked, Stop> {
        steps::step(format!("checking replay {}", short(&candidate.head)));
        let replay = self.run_waiting(
            ctx,
            &format!("{holder}:replay"),
            &candidate.head,
            recheck.checks,
            recheck.families,
            options,
        );
        if steps::stop_requested() {
            return Err(stopped());
        }
        let replay = replay.map_err(|error| {
            refused(
                candidate,
                recheck
                    .planned()
                    .iter()
                    .map(|check| (check, Outcome::Incomplete, error.to_string())),
                "run ignite land again",
            )
        })?;
        let checks = &recheck.judged(&replay);
        if checks.iter().all(|check| {
            matches!(
                verdict(&replay, check),
                Some(Outcome::Pass | Outcome::Flaky)
            )
        }) {
            return Ok(Checked::Ready(vec![line(
                "recheck",
                format!(
                    "{} passed on {}",
                    recheck.describe(),
                    short(&candidate.head)
                ),
            )]));
        }

        let failed: Vec<_> = checks
            .iter()
            .filter(|check| verdict(&replay, check) == Some(Outcome::Fail))
            .cloned()
            .collect();
        let baseline = if failed.is_empty() {
            Ok(Vec::new())
        } else {
            steps::step(format!("comparing with staging {}", short(&candidate.onto)));
            self.run_waiting(
                ctx,
                &format!("{holder}:base"),
                &candidate.onto,
                &failed,
                &[],
                options,
            )
        };
        if steps::stop_requested() {
            return Err(stopped());
        }
        let tip = ctx
            .git
            .tip(&ctx.config.repository.staging)
            .map_err(|error| Box::new(error_reply(&error)))?;
        if tip != candidate.onto {
            return Ok(Checked::Moved(tip));
        }

        let confirmed: Vec<_> = baseline
            .iter()
            .flatten()
            .filter(|result| result.outcome == Outcome::Fail)
            .collect();
        let mut excused = Excused::new();
        let unfiled = if confirmed.is_empty() {
            BTreeMap::new()
        } else {
            match file_confirmed_failures(
                ctx,
                &candidate.onto,
                &confirmed,
                replay
                    .iter()
                    .filter_map(|verdict| verdict.failed_key.as_ref()),
                &mut excused,
            ) {
                Ok(unfiled) => unfiled,
                Err(ConfirmError::Moved(tip)) => return Ok(Checked::Moved(tip)),
                Err(ConfirmError::TipError(error)) => return Err(Box::new(error_reply(&error))),
            }
        };
        report_recheck(
            candidate,
            checks,
            &replay,
            &baseline,
            &ReplayRegressions { excused, unfiled },
            options,
            switch_on,
        )
    }
}

fn report_recheck(
    candidate: &Rebased,
    checks: &[CheckName],
    replay: &[CheckVerdict],
    baseline: &Result<Vec<CheckVerdict>, Error>,
    regressions: &ReplayRegressions,
    options: &RunOptions,
    switch_on: &[CheckName],
) -> Result<Checked, Stop> {
    let mut lines = Vec::new();
    let mut failures = Vec::new();
    let mut needs_rebase = false;
    for check in checks {
        let result = replay.iter().find(|result| result.check == *check);
        let outcome = verdict(replay, check).unwrap_or(Outcome::Incomplete);
        let reason = match outcome {
            Outcome::Pass | Outcome::Flaky => {
                lines.push(line(
                    "recheck",
                    format!("{check} passed on {}", short(&candidate.head)),
                ));
                continue;
            }
            Outcome::Fail => match baseline.as_ref().map(|base| verdict(base, check)) {
                // Staging does not compile either. The tip round that finds it reverts the
                // landing that broke it, so this landing is not held back meanwhile.
                Ok(Some(Outcome::Fail)) if build_failed(baseline, check) => {
                    lines.push(line(
                        "known",
                        format!(
                            "{check} does not compile on staging {} either",
                            short(&candidate.onto)
                        ),
                    ));
                    continue;
                }
                Ok(Some(Outcome::Pass | Outcome::Flaky)) => {
                    needs_rebase = true;
                    format!("passes on staging {}", short(&candidate.onto))
                }
                Ok(Some(Outcome::Fail)) => match regressions.excused.get(check) {
                    Some(ticket)
                        if options.ticket.as_ref() != Some(ticket)
                            && !switch_on.contains(check) =>
                    {
                        lines.push(line(
                            "known",
                            format!("{check} already fails on staging ({ticket})"),
                        ));
                        continue;
                    }
                    Some(_) => {
                        needs_rebase = true;
                        "the landing must pass this check to resolve its regression".to_owned()
                    }
                    None => match regressions.unfiled.get(check) {
                        Some(UnfiledRegression::Passed) => {
                            needs_rebase = true;
                            UnfiledRegression::Passed.to_string()
                        }
                        Some(problem) => format!("the check already fails on staging. {problem}"),
                        None => "the staging regression could not be filed".to_owned(),
                    },
                },
                Ok(Some(Outcome::Incomplete) | None) => {
                    format!(
                        "has no conclusive result on staging {}",
                        short(&candidate.onto)
                    )
                }
                Err(error) => format!("could not compare with staging: {error}"),
            },
            Outcome::Incomplete => "the replay check did not complete".to_owned(),
        };
        let output = result.map_or("", |result| result.output.as_str());
        let message = if output.is_empty() {
            reason
        } else {
            format!("{reason}\n{output}")
        };
        failures.push((check, outcome, message));
    }
    if failures.is_empty() {
        return Ok(Checked::Ready(lines));
    }
    let unresolved = regressions
        .unfiled
        .values()
        .any(|problem| *problem != UnfiledRegression::Passed);
    let retry = retry_regression_filing(regressions.unfiled.values());
    let next = match (needs_rebase, !unresolved) {
        (true, true) => {
            "test and fix the check with the staging changes, then run ignite land again".to_owned()
        }
        (true, false) => {
            format!("test and fix the new failures with the staging changes, then {retry}")
        }
        (false, false) => retry.to_owned(),
        (false, true) => {
            "run ignite land again. If the replay check remains unresolved, release with its output"
                .to_owned()
        }
    };
    Err(refused(candidate, failures, &next))
}

/// The outcome of `check` among `verdicts`. A check left incomplete by a failed build counts as
/// failed: for a build family that is the code not compiling, the failure the replay looks for.
fn verdict(verdicts: &[CheckVerdict], check: &CheckName) -> Option<Outcome> {
    verdicts.iter().find(|v| v.check == *check).map(|v| {
        if v.build_failed {
            Outcome::Fail
        } else {
            v.outcome
        }
    })
}

/// Whether `check` was left incomplete by a failed build in `verdicts`.
fn build_failed(verdicts: &Result<Vec<CheckVerdict>, Error>, check: &CheckName) -> bool {
    verdicts
        .iter()
        .flatten()
        .any(|v| v.check == *check && v.build_failed)
}

#[allow(clippy::unnecessary_box_returns)]
fn refused<'a>(
    candidate: &Rebased,
    failures: impl IntoIterator<Item = (&'a CheckName, Outcome, String)>,
    next: &str,
) -> Stop {
    let mut lines = vec![line(
        "failed",
        format!(
            "replay {} onto staging {} was not pushed",
            short(&candidate.head),
            short(&candidate.onto)
        ),
    )];
    let failures: Vec<_> = failures
        .into_iter()
        .map(|(check, outcome, message)| {
            let label = if outcome == Outcome::Fail {
                "failed"
            } else {
                "incomplete"
            };
            lines.push(line(label, format!("{check}: {message}")));
            json!({ "check": check, "outcome": outcome, "message": message })
        })
        .collect();
    lines.push(line("next", next));
    Box::new(Reply {
        exit: Exit::CheckFailed,
        text: render(&lines),
        json: Some(json!({"failures": failures, "next": next})),
        handle: None,
    })
}
