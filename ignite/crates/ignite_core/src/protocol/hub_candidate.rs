//! The verdict of a release candidate run: `ignite candidate <commit>` answers whether every
//! regression check has passed at one commit on this machine's platform.
//!
//! The run lists every regression family that applies to the machine's platform at the commit,
//! reuses stored results as the rest of Ignite does, runs the checks that have none, and sends
//! the hub one verdict for the commit and platform (`POST /candidates`). A failing check is
//! reported as a tip round reports one: the open regression ticket for the check is kept, or
//! one is filed. The verdict itself files nothing.

use serde::{Deserialize, Serialize};

use crate::config::Os;
use crate::ids::{CheckName, Commit, MachineId};
use crate::time::Timestamp;

/// How a candidate run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateOutcome {
    /// Every regression check that applies to the platform has a pass.
    Pass,
    /// At least one check failed; [`CandidateVerdict::failing`] names them.
    Fail,
    /// No check failed, but some have no result: a family this machine does not run or cannot
    /// list, or a check whose run did not finish. [`CandidateVerdict::missing`] names them.
    Incomplete,
}

/// `POST /candidates`: one candidate run's verdict for a commit on one platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateVerdict {
    pub commit: Commit,
    pub platform: Os,
    pub outcome: CandidateOutcome,
    /// The checks that failed, sorted.
    #[serde(default)]
    pub failing: Vec<CheckName>,
    /// The checks the hub has switched off as flaky, which the run skipped, sorted.
    #[serde(default)]
    pub skipped_flaky: Vec<CheckName>,
    /// What kept the verdict from being a pass without a failure, sorted: the name of each
    /// family this machine does not run or could not list, and each check whose run left no
    /// result.
    #[serde(default)]
    pub missing: Vec<String>,
    /// The machine that ran the candidate.
    pub machine: MachineId,
    /// When the run started, absent from a daemon built before it was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<Timestamp>,
    /// When the run finished.
    pub at: Timestamp,
}

impl CandidateVerdict {
    /// The verdict as lines for the terminal: the outcome, then each failing, missing and
    /// skipped name.
    #[must_use]
    pub fn render(&self) -> String {
        let outcome = match self.outcome {
            CandidateOutcome::Pass => "pass",
            CandidateOutcome::Fail => "fail",
            CandidateOutcome::Incomplete => "incomplete",
        };
        let mut lines = vec![format!(
            "candidate {} on {}: {outcome}",
            self.commit, self.platform
        )];
        lines.extend(self.failing.iter().map(|check| format!("failed   {check}")));
        lines.extend(self.missing.iter().map(|name| format!("missing  {name}")));
        lines.extend(
            self.skipped_flaky
                .iter()
                .map(|check| format!("skipped  {check} (switched off as flaky)")),
        );
        lines.join("\n")
    }
}

/// One file of a release build, with its size as built and gzip-compressed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateSizeFile {
    /// The file's path in the build's output folder.
    pub path: String,
    /// Its size in bytes as built.
    pub raw: u64,
    /// Its size in bytes after gzip compression.
    pub compressed: u64,
    /// The download group the file belongs to, such as `base`, when the build says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// The size report a release build writes: each file it would ship, raw and compressed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateSizeReport {
    pub files: Vec<CandidateSizeFile>,
}

impl CandidateSizeReport {
    /// The total raw and compressed bytes of every file.
    #[must_use]
    pub fn totals(&self) -> (u64, u64) {
        self.files.iter().fold((0, 0), |(raw, compressed), file| {
            (raw + file.raw, compressed + file.compressed)
        })
    }
}

/// `POST /candidates/size`: the size report of a release build of a commit for one platform.
/// The hub keeps it beside that commit and platform's verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateSize {
    pub commit: Commit,
    pub platform: Os,
    pub report: CandidateSizeReport,
}

/// What the hub holds for a commit on one platform: the newest run's verdict and the newest
/// size report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateRecord {
    pub verdict: CandidateVerdict,
    #[serde(default)]
    pub size: Option<CandidateSizeReport>,
}

/// `GET /candidates?commit=<sha>`: what the hub holds for the commit, one record per platform
/// that ran it, sorted by platform.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateRecords {
    pub records: Vec<CandidateRecord>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verdict_round_trips_through_json_with_snake_case_outcomes() {
        let verdict = CandidateVerdict {
            commit: Commit::new("abc1234").unwrap(),
            platform: Os::Windows,
            outcome: CandidateOutcome::Incomplete,
            failing: Vec::new(),
            skipped_flaky: vec![CheckName::new("unit:flaky").unwrap()],
            missing: vec!["client".to_owned()],
            machine: MachineId::new("m-1").unwrap(),
            started: None,
            at: Timestamp::EPOCH,
        };
        let json = serde_json::to_value(&verdict).unwrap();
        assert_eq!(json["outcome"], "incomplete");
        let back: CandidateVerdict = serde_json::from_value(json).unwrap();
        assert_eq!(back, verdict);
    }
}
