//! One candidate run: fetch the commit, run its checks, build the verdict and send it.

use std::fmt::Write as _;
use std::sync::Arc;

use ignite_core::ids::Commit;
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::protocol::hub::{CandidateOutcome, CandidateVerdict};
use ignite_core::time::Timestamp;
use ignite_core::traits::{Error, Result};

use crate::server::Context;
use crate::tip::{TipWork, WholeRun, run_whole};

/// What became of sending the verdict to the hub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Stored,
    /// The hub answered 404: it does not store candidate verdicts yet.
    NotStored,
    /// The hub refused the verdict or could not be reached.
    Failed(Error),
}

/// Fetches `commit`, runs every regression check that applies to this machine's platform there
/// (see `crate::tip::run_whole`), and sends the verdict to the hub.
pub fn run(
    ctx: &Context,
    work: &Arc<dyn TipWork>,
    host: &str,
    commit: &Commit,
) -> Result<(CandidateVerdict, Sent)> {
    let started = ctx.clock.now();
    crate::steps::step(format!("fetching {commit}"));
    ctx.git.fetch_commit(commit)?;
    let whole = run_whole(ctx, work, host, commit)?;
    let verdict = verdict(ctx, commit, started, whole);
    let sent = match ctx.hub.candidate_verdict(&verdict) {
        Ok(true) => Sent::Stored,
        Ok(false) => Sent::NotStored,
        Err(error) => Sent::Failed(error),
    };
    Ok((verdict, sent))
}

/// The verdict of `whole`: a failure decides it, then anything missing, else it is a pass.
fn verdict(
    ctx: &Context,
    commit: &Commit,
    started: Timestamp,
    whole: WholeRun,
) -> CandidateVerdict {
    let outcome = if !whole.failing.is_empty() {
        CandidateOutcome::Fail
    } else if !whole.missing.is_empty() {
        CandidateOutcome::Incomplete
    } else {
        CandidateOutcome::Pass
    };
    CandidateVerdict {
        commit: commit.clone(),
        platform: whole.platform,
        outcome,
        failing: whole.failing,
        skipped_flaky: whole.skipped_flaky,
        missing: whole.missing,
        machine: ctx.machine.clone(),
        started: Some(started),
        at: ctx.clock.now(),
    }
}

/// The verb's reply: the verdict printed, with whether the hub stored it, and the exit code of
/// the outcome, or 4 when the hub could not be reached.
pub(super) fn reply(verdict: &CandidateVerdict, sent: &Sent) -> Reply {
    let mut text = verdict.render();
    let exit = match sent {
        Sent::Failed(error @ Error::Unreachable(_)) => {
            let _ = write!(text, "\noffline  the verdict was not stored: {error}");
            Exit::Unreachable
        }
        Sent::Failed(error) => {
            let _ = write!(text, "\nfailed   the verdict was not stored: {error}");
            outcome_exit(verdict.outcome)
        }
        Sent::NotStored => {
            text.push_str("\nnote     the hub does not store candidate verdicts yet");
            outcome_exit(verdict.outcome)
        }
        Sent::Stored => outcome_exit(verdict.outcome),
    };
    let mut json = serde_json::to_value(verdict).ok();
    if let Some(serde_json::Value::Object(fields)) = json.as_mut() {
        fields.insert(
            "stored".to_owned(),
            serde_json::Value::Bool(*sent == Sent::Stored),
        );
    }
    Reply {
        exit,
        text,
        json,
        handle: None,
    }
}

fn outcome_exit(outcome: CandidateOutcome) -> Exit {
    match outcome {
        CandidateOutcome::Pass => Exit::Success,
        CandidateOutcome::Fail | CandidateOutcome::Incomplete => Exit::CheckFailed,
    }
}
