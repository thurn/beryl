//! What the updater tells the app's log, so that a slow or failed update can be explained
//! afterwards from the log alone: when each poll ran and how it ended, how large a new version
//! is, how long its download took, and each download try that failed and will be retried.
//!
//! This crate depends on no logging crate. The app passes a [`Report`] in [`super::Config`]
//! that writes to its own log, and [`quiet`] drops everything.

use std::time::Duration;

use serde_json::{Value, json};

use super::Outcome;
use crate::manifest::File as Listed;

/// How much a report matters to someone reading the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// What the updater did as expected.
    Info,
    /// A failure that the updater retries or gives up on until the next poll.
    Warn,
}

/// Where the updater reports what it did: a message and its fields.
pub type Report = fn(Severity, &str, Value);

/// The [`Report`] that drops everything, for a build or test with no log.
pub fn quiet(_: Severity, _: &str, _: Value) {}

/// Reports how one poll ended and how long it took, downloads included.
pub(super) fn poll(report: Report, outcome: &Outcome, took: Duration) {
    let (kind, severity) = match outcome {
        Outcome::Unchanged => ("unchanged", Severity::Info),
        Outcome::Running => ("running", Severity::Info),
        Outcome::Present(_) => ("present", Severity::Info),
        Outcome::Built(_) => ("built", Severity::Info),
        Outcome::Refused(_) => ("refused", Severity::Warn),
        Outcome::Mismatch(_) => ("mismatch", Severity::Warn),
        Outcome::Failed(_) => ("failed", Severity::Warn),
        Outcome::Stopped => ("stopped", Severity::Info),
    };
    report(
        severity,
        "poll",
        json!({ "outcome": kind, "detail": outcome.to_string(), "ms": millis(took) }),
    );
}

/// Reports a manifest naming a version that is not on disk yet: its commit, and the count and
/// total size of its base files, before any of them is downloaded.
pub(crate) fn found(report: Report, sha: &str, base: &[&Listed]) {
    let bytes: u64 = base.iter().map(|file| file.size).sum();
    report(
        Severity::Info,
        "new version",
        json!({ "sha": sha, "files": base.len(), "bytes": bytes }),
    );
}

/// Reports the end of a version's download: how many files were not in the store already and
/// had to be fetched, their total size, and how long it took.
pub(crate) fn downloaded(report: Report, sha: &str, files: usize, bytes: u64, took: Duration) {
    report(
        Severity::Info,
        "downloaded",
        json!({ "sha": sha, "files": files, "bytes": bytes, "ms": millis(took) }),
    );
}

/// Reports a download try that failed for a reason that may pass, and how long the updater
/// waits before the next try.
pub(crate) fn retry(report: Report, path: &str, why: &str, delay: Duration) {
    report(
        Severity::Warn,
        "download retry",
        json!({ "path": path, "error": why, "delay_ms": millis(delay) }),
    );
}

/// Reports a compressed copy of a file that could not be used, after which the updater
/// downloads the file itself.
pub(crate) fn unusable_copy(report: Report, path: &str, why: &str) {
    report(
        Severity::Warn,
        "compressed copy unusable",
        json!({ "path": path, "error": why }),
    );
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
