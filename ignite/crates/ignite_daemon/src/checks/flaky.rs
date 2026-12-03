//! The report of a check that failed and then passed on the same inputs, and what the failed
//! try said about why it failed.

use std::fs;
use std::path::Path;

use ignite_core::ids::Commit;
use ignite_core::manifest::Family;
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::FlakyReport;

use super::{Keyed, Reported};
use crate::server::Context;

/// What the try in which a check first failed said beyond the failure itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FirstTry {
    /// A signal or a cancellation ended the check, not its own failure: the adapter said so,
    /// or a signal ended the whole command.
    pub interrupted: bool,
    /// How many checks failed in that command.
    pub failed_in_command: u32,
}

/// How many different checks `reported` says failed in one command.
pub(super) fn failed_checks(reported: &[Reported]) -> u32 {
    let mut failing: Vec<&str> = reported
        .iter()
        .filter(|r| r.outcome == Outcome::Fail)
        .map(|r| r.check.as_str())
        .collect();
    failing.sort_unstable();
    failing.dedup();
    u32::try_from(failing.len()).unwrap_or(u32::MAX)
}

/// How many lines of a failed run's output a flaky report carries.
const FLAKY_OUTPUT_LINES: usize = 40;

/// The report of `keyed`, which failed in the run whose output is `output` and then passed.
///
/// A flaky report names its command by the machine and the path of the failed run's saved
/// output, which is the same for every check that failed in that run, so the hub can tell
/// one fault of the machine that made many checks flake from flaky checks.
pub(super) fn report(
    ctx: &Context,
    commit: Commit,
    keyed: &Keyed,
    family: &Family,
    output: Option<&Path>,
    first: FirstTry,
) -> FlakyReport {
    FlakyReport {
        check: keyed.key.check.clone(),
        hash: keyed.key.hash.clone(),
        commit,
        machine: ctx.machine.clone(),
        always: family.always,
        command: output.map_or_else(String::new, |o| format!("{}:{}", ctx.machine, o.display())),
        output: output.map(output_tail).unwrap_or_default(),
        interrupted: first.interrupted,
        failed_in_command: first.failed_in_command,
    }
}

/// The last lines of a saved output; empty if it cannot be read.
fn output_tail(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(FLAKY_OUTPUT_LINES)..].join("\n")
}
