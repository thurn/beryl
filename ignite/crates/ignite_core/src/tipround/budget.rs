//! How a round split its checks by the tip budget, as its record keeps it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::config::Os;
use crate::ids::Commit;

/// How a round split its checks by the tip budget. Costs are in billions of instructions, from
/// each check's recorded median cost.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoundBudget {
    /// Only remaining runs are counted when the round uses a saved budget decision.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reused: bool,
    /// The budget in seconds at `rate`: `[tip] seconds`, or `[tip] billions` converted.
    pub seconds: f64,
    /// Billions of instructions per second of wall time that seconds converted at: the hub's
    /// rate for `tip`-class check commands.
    pub rate: f64,
    /// Checks that ran before `master` moved whatever the budget: cached failures run again,
    /// and checks with an open regression ticket.
    pub forced: u32,
    pub forced_billions: f64,
    /// Checks past the budget whose newest result was older than [`crate::tipround::STALE_S`]
    /// at the round's start, which ran before `master` moved within a quarter of the budget.
    /// They are not counted in [`RoundBudget::within`] or [`RoundBudget::after`].
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stale: u32,
    #[serde(default, skip_serializing_if = "is_zero_billions")]
    pub stale_billions: f64,
    /// Checks chosen by score within the budget, which ran before `master` moved.
    pub within: u32,
    pub within_billions: f64,
    /// Checks past the budget, which ran after `master` moved, or wait for a later round when
    /// it did not move.
    pub after: u32,
    pub after_billions: f64,
    /// Seconds from the start of the round until `master` moved; `None` when it did not.
    pub master_s: Option<f64>,
    /// For each family, how many of the checks the round set out to run it never ran: those a
    /// newer tip kept from running ([`RoundBudget::ended_by`]), or, when `master` did not move,
    /// the checks past the budget, which wait for a later round. Empty when the round ran every
    /// check it set out to. The hub reads it to say why tip verification missed a check that a
    /// landing then found failing (see "Tip verification" in `docs/ignite.md`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unrun: BTreeMap<String, u32>,
    /// For each family, how many of the checks the round set out to run it left to other
    /// machines. When the round came to the family, other machines held the claims on all of
    /// its batches or had stored results for all of its checks, so the round neither built nor
    /// listed it. These checks are not in [`RoundBudget::unrun`]: another machine runs them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub elsewhere: BTreeMap<String, u32>,
    /// For each family, how many of the checks listed at the tip the round left out because
    /// their platform's results were deferred: the platform's family is in `defer_platforms`,
    /// or the fleet had the platform's machines off, checks-only or waited for, and no stored
    /// pass answered the check. A deferred check is not run by this round on any machine, and
    /// is not in [`RoundBudget::unrun`]. The platform catches up after `master` moves. The hub
    /// reads it so that a round which deferred a check is not taken for one that found the
    /// check unchanged.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deferred: BTreeMap<String, u32>,
    /// For each family in [`RoundBudget::deferred`], the platforms whose checks the round
    /// deferred. The hub reads it so that a check failing on one platform is not blamed on a
    /// deferral of another: a round on a Linux machine defers the family's Linux and Windows
    /// checks and says nothing about its macOS checks. Rows written before this field existed
    /// have none, and the hub then assumes every platform was deferred.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deferred_on: BTreeMap<String, BTreeSet<Os>>,
    /// The newer `staging` tip that ended the round before it ran every check it set out to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_by: Option<Commit>,
    /// Checks past the budget that a failed round ran before it reported: the rest of a family
    /// whose failure the culprit search pinned on one landing, among the checks whose inputs that
    /// landing changed. Their failures are reported in the same round with the same culprit.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub swept: u32,
    /// Checks forced before `master` moves because an earlier round that failed had selected
    /// them and never ran them. They are counted in [`RoundBudget::forced`] too.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub carried: u32,
    /// Whether `master` was held back when the round started, so that a failure stopped none
    /// of its families and the round also ran the checks past the budget.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub master_held: bool,
    /// How many of the checks the round selected to run before `master` moves (within the
    /// budget, forced and carried) have a verdict at its end.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub selected_ran: u32,
    /// How many of those selected checks the round never ran because a failure stopped it. A
    /// round whose `stopped` is zero gave a verdict on every check it selected.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stopped: u32,
    /// The families whose check commands ran past the `tip_seconds` of their family budget in
    /// this round (see `crate::family_budget`). Reported only: it never holds `master`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub over_budget: Vec<crate::family_budget::Overrun>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes the field by reference.
fn is_zero(count: &u32) -> bool {
    *count == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes the field by reference.
fn is_zero_billions(billions: &f64) -> bool {
    *billions == 0.0
}

impl RoundBudget {
    /// The budget in billions of instructions.
    pub fn billions(&self) -> f64 {
        self.seconds * self.rate
    }

    /// How completely the round covered the checks it selected, as a clause for
    /// [`RoundBudget::summary`]: empty when it ran all of them, nothing was carried and no
    /// family spent past its budget.
    fn coverage(&self) -> String {
        let mut parts = Vec::new();
        if self.master_held {
            parts.push("master held, every family run".to_owned());
        }
        if self.carried > 0 {
            parts.push(format!("{} carried from a failed round", self.carried));
        }
        if self.stopped > 0 {
            parts.push(format!(
                "{} of {} selected ran, {} stopped by a failure",
                self.selected_ran,
                self.selected_ran + self.stopped,
                self.stopped
            ));
        }
        parts.extend(crate::family_budget::warning(&self.over_budget));
        parts
            .iter()
            .fold(String::new(), |text, part| text + "; " + part)
    }

    /// The split in one line, as the round's log line and `ignite status` show it.
    pub fn summary(&self) -> String {
        use crate::budget::billions_text as b;
        let master = self.master_s.map_or_else(
            || "master did not move".to_owned(),
            |s| format!("master moved after {:.1} minutes", s / 60.0),
        );
        let coverage = self.coverage();
        if self.reused {
            return format!(
                "saved tip budget: {} checks before promotion, {} rechecks, {} after; \
                 {master}{coverage}",
                self.within, self.forced, self.after,
            );
        }
        let stale = if self.stale > 0 {
            format!(
                ", {} stale ({} billion)",
                self.stale,
                b(self.stale_billions)
            )
        } else {
            String::new()
        };
        format!(
            "budget {:.0} s at {:.1} billion/s = {} billion: {} checks within ({} billion), {} \
             forced ({} billion){stale}, {} after ({} billion); {master}{coverage}",
            self.seconds,
            self.rate,
            b(self.billions()),
            self.within,
            b(self.within_billions),
            self.forced,
            b(self.forced_billions),
            self.after,
            b(self.after_billions),
        )
    }
}
