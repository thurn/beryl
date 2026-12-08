//! Bounded evidence of what this round initially decided for particular checks.

use std::collections::{HashMap, HashSet};

use ignite_core::ids::CheckName;
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::ResultKey;
use ignite_core::tipround::{CheckDecision, Decision, ROUND_DECISION_LIMIT};

use super::split::Split;
use super::{TipCheck, TipRun};

pub(super) fn collect<'a>(
    checks: impl Iterator<Item = &'a TipCheck>,
    cached: &HashMap<ResultKey, TipRun>,
    split: &Split<'_>,
    regressions: &HashSet<CheckName>,
) -> Vec<CheckDecision> {
    // At this point ordinary check verdicts came from plan_runs' cache lookup. Keep
    // reported checks first, then a representative of each kind of decision per family.
    // Missing entries cannot establish a decision about any individual check.
    let mut watched = Vec::new();
    let mut samples = Vec::new();
    let mut seen = HashSet::new();
    let cache_and_scope = checks.filter_map(|check| {
        if cached
            .get(&check.key)
            .is_some_and(|run| run.outcome == Outcome::Pass)
        {
            Some((check, Decision::ReusedPass))
        } else {
            (!check.runnable).then_some((check, Decision::OutsideRunnableSet))
        }
    });
    let after = split
        .after
        .iter()
        .map(|&check| (check, Decision::AfterPromotion));
    for (check, decision) in cache_and_scope.chain(after) {
        if regressions.contains(&check.check) {
            watched.push((check, decision));
            if watched.len() == ROUND_DECISION_LIMIT {
                break;
            }
        } else if samples.len() < ROUND_DECISION_LIMIT && seen.insert((&check.family, decision)) {
            samples.push((check, decision));
        }
    }
    watched
        .into_iter()
        .chain(samples)
        .take(ROUND_DECISION_LIMIT)
        .map(|(check, decision)| CheckDecision {
            key: check.key.clone(),
            decision,
        })
        .collect()
}
