//! Checks that run on an overlapping replay before it takes the push lease.

use std::collections::BTreeMap;

use serde_json::json;

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::traits::Error;

use super::super::base::{ConfirmError, file_confirmed_failures};
use super::super::env::CheckVerdict;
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

impl Landing {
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
        let replay = self.checks_and_families_in_landing_tree(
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
                "run ignite land again when a landing tree is free",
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
            self.checks_in_landing_tree(
                ctx,
                &format!("{holder}:base"),
                &candidate.onto,
                &failed,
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
