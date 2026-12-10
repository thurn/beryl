//! The lines of a gate's output about whole families: the `budget` warning for families that
//! spent past their family budget, and the `deferred`, `known` and `carried` lines.

use std::collections::BTreeMap;

use ignite_core::family_budget::{self, Overrun, Place, Spent};

use super::GateRun;
use crate::checks::Checks;

impl Checks {
    /// The families in `spent` that passed a limit of their manifest's `budget` that applies at
    /// `place`.
    pub(crate) fn over_budget(
        &self,
        spent: &BTreeMap<String, Spent>,
        place: Place,
    ) -> Vec<Overrun> {
        let budgets = self
            .families()
            .filter_map(|(name, family)| Some((name, family.budget.as_ref()?)));
        family_budget::overruns(budgets, spent, place)
    }
}

/// The `budget` warning line: the families whose check commands spent past their family budget
/// in this gate, with what they spent. It never refuses the landing.
pub(super) fn over_budget_line(gated: &GateRun) -> Option<(String, String)> {
    family_budget::warning(&gated.over_budget).map(|text| ("budget".to_owned(), text))
}

/// The `deferred` line: the families this machine does not run that tip verification runs.
pub(super) fn deferred_line(gated: &GateRun) -> Option<(String, String)> {
    let n = gated.deferred.len();
    let families = if n == 1 { "family" } else { "families" };
    (n > 0).then(|| {
        (
            "deferred".to_owned(),
            format!(
                "{n} {families} this machine does not run, left to tip verification: {}",
                gated.deferred.join(", ")
            ),
        )
    })
}

/// The `unmeasured` line: the families whose listing could not measure this machine, which
/// tip verification runs on the machines that can (see `unmeasured.rs`).
pub(super) fn unmeasured_line(gated: &GateRun) -> Option<(String, String)> {
    let names = &gated.run.unmeasured;
    let families = if names.len() == 1 {
        "family"
    } else {
        "families"
    };
    (!names.is_empty()).then(|| {
        (
            "unmeasured".to_owned(),
            format!(
                "{} {families} this machine cannot measure, left to tip verification: {}",
                names.len(),
                names.join(", ")
            ),
        )
    })
}

/// The `known` line: the checks left out because they already fail at the tip, with their
/// regression tickets.
pub(super) fn known_line(gated: &GateRun) -> Option<(String, String)> {
    let n = gated.known_failing.len();
    let checks = if n == 1 { "check" } else { "checks" };
    (n > 0).then(|| {
        let named: Vec<String> = gated
            .known_failing
            .iter()
            .map(|(check, ticket)| format!("{check} ({ticket})"))
            .collect();
        (
            "known".to_owned(),
            format!(
                "{n} {checks} left out as known-failing: they fail at the tip too: {}",
                named.join(", ")
            ),
        )
    })
}

/// The `carried` line: the families an earlier pass of the landing judged, which this pass
/// did not judge again because the commits landed since touch none of their inputs.
pub(super) fn carried_line(gated: &GateRun) -> Option<(String, String)> {
    let n = gated.carried.len();
    let families = if n == 1 { "family" } else { "families" };
    (n > 0).then(|| {
        (
            "carried".to_owned(),
            format!(
                "{n} {families} from the earlier pass: the commits landed since touch none of \
                 their inputs"
            ),
        )
    })
}
