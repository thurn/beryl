//! Running every regression check of one commit that applies to this machine's platform, outside
//! a tip round, for a release candidate run (see `crate::candidate`).
//!
//! It uses a round's machinery: the listing in a leased landing tree, the result cache, batches
//! cut by recorded cost and claimed from the hub, and several families at once, each in a
//! landing tree of its own, with one tree always left free for landings
//! ([`TipWork::parallel`]). It runs every check that has no stored result, not only those whose
//! inputs changed, and no newer tip or failure stops it ([`RunPhase::Candidate`]). It moves no
//! branch, searches for no culprit and reverts nothing.
//!
//! Which checks apply: every check the listing keys for no platform, which a pass stored by a
//! machine of any platform satisfies, and every check keyed for this platform, which only a
//! pass stored for this platform satisfies. Checks keyed for another platform, and those of
//! exploration families, are dropped. A check this machine cannot run (its family is not one
//! the machine runs) still counts when another machine stored its result; without one, its
//! family is named in [`WholeRun::missing`].

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use ignite_core::config::Os;
use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{FoundBy, RegressionReport, ResultKey};
use ignite_core::tipround::CulpritSearch;
use ignite_core::traits::{Error, Result};

use super::families::RunPhase;
use super::round::require_running;
use super::{ListingPhase, TipCheck, TipRun, TipVerifier, TipWork, settle_runs, tail};
use crate::server::Context;

/// What [`run_whole`] found at a commit, each list sorted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeRun {
    /// The platform the checks were chosen for.
    pub platform: Os,
    /// The checks that failed.
    pub failing: Vec<CheckName>,
    /// The checks the hub switched off as flaky, which were not run.
    pub skipped_flaky: Vec<CheckName>,
    /// The families with no result that this machine does not run or could not list, and the
    /// checks it runs whose run left no result.
    pub missing: Vec<String>,
}

/// Lists and runs every regression check at `commit` for this machine's platform, as the module
/// documentation describes, and reports each failing check that has no open regression ticket
/// through the hub's regression route, as a tip round does. `host` is the machine's name in
/// `ignite.toml`, which says its platform.
pub fn run_whole(
    ctx: &Context,
    work: &Arc<dyn TipWork>,
    host: &str,
    commit: &Commit,
) -> Result<WholeRun> {
    let mut verifier = TipVerifier::new(work.clone(), String::new()).with_host(host);
    let platform = verifier
        .local_platform(ctx)
        .ok_or_else(|| Error::Invalid("this machine's platform is not known".to_owned()))?;
    let exploration = work.exploration_families();
    crate::steps::step(format!("listing every regression family at {commit}"));
    let mut listing = work.checks(ctx, commit, ListingPhase::All)?;
    require_running()?;
    let applies = |check: &TipCheck| {
        !exploration.contains(&check.family) && check.key.platform.is_none_or(|os| os == platform)
    };
    listing.checks.retain(applies);
    listing.off.retain(applies);
    listing.unlisted.retain(|missing| {
        !exploration.contains(&missing.family)
            && (missing.platforms.is_empty() || missing.platforms.contains(&platform))
    });
    verifier.record_listing(&listing);
    let checks = listing.checks;
    let mut verdicts: HashMap<ResultKey, TipRun> = HashMap::new();
    TipVerifier::fill_from_cache(ctx, &checks, &mut verdicts)?;
    let to_run: Vec<&TipCheck> = checks
        .iter()
        .filter(|check| check.runnable && !verdicts.contains_key(&check.key))
        .collect();
    if !to_run.is_empty() {
        let (_, runs, _) = verifier.run_families(ctx, commit, &to_run, RunPhase::Candidate)?;
        settle_runs(&checks, runs, &mut verdicts, &mut verifier.own_outputs);
        // A batch another machine held may have finished meanwhile.
        TipVerifier::fill_from_cache(ctx, &checks, &mut verdicts)?;
    }
    let mut failing: Vec<&TipCheck> = Vec::new();
    let mut missing = BTreeSet::new();
    for check in &checks {
        match verdicts.get(&check.key).map(|run| run.outcome) {
            Some(Outcome::Pass | Outcome::Flaky) => {}
            Some(Outcome::Fail) => failing.push(check),
            Some(Outcome::Incomplete) | None if check.runnable => {
                missing.insert(check.check.to_string());
            }
            Some(Outcome::Incomplete) | None => {
                missing.insert(check.family.clone());
            }
        }
    }
    for unlisted in &listing.unlisted {
        missing.insert(unlisted.family.clone());
    }
    report_failures(ctx, commit, &failing, &verdicts, &verifier.own_outputs);
    let names = |checks: &mut dyn Iterator<Item = &TipCheck>| -> Vec<CheckName> {
        let set: BTreeSet<CheckName> = checks.map(|check| check.check.clone()).collect();
        set.into_iter().collect()
    };
    Ok(WholeRun {
        platform,
        failing: names(&mut failing.iter().copied()),
        skipped_flaky: names(&mut listing.off.iter()),
        missing: missing.into_iter().collect(),
    })
}

/// Reports each of `failing` that has no open regression ticket to the hub's regression route,
/// which files a ticket or adds the check to an open one, as a tip round reports a failure. No
/// culprit search runs: the report's range is from `master`, when it lies before `commit`, to
/// `commit`. A report the hub refuses is logged and the run goes on.
fn report_failures(
    ctx: &Context,
    commit: &Commit,
    failing: &[&TipCheck],
    verdicts: &HashMap<ResultKey, TipRun>,
    own_outputs: &HashSet<String>,
) {
    if failing.is_empty() {
        return;
    }
    let open: HashSet<CheckName> = ctx
        .hub
        .open_regressions()
        .unwrap_or_default()
        .into_iter()
        .map(|regression| regression.check)
        .collect();
    let last_good = ctx
        .git
        .tip(&ctx.config.repository.master)
        .ok()
        .filter(|master| master != commit && ctx.git.is_ancestor(master, commit).unwrap_or(false))
        .unwrap_or_else(|| commit.clone());
    for check in failing.iter().filter(|check| !open.contains(&check.check)) {
        let output = verdicts
            .get(&check.key)
            .and_then(|run| run.output.as_deref())
            .map(|output| tail(output, own_outputs))
            .unwrap_or_default();
        let report = RegressionReport {
            check: check.check.clone(),
            first_bad: commit.clone(),
            last_good: last_good.clone(),
            caused_by: None,
            output,
            suspects: Vec::new(),
            platform: check.key.platform,
            search: Some(CulpritSearch::NotRun {
                why: "a release candidate run does not search for culprits".to_owned(),
            }),
            found_by: FoundBy::TipVerification,
            detected_at: Some(commit.clone()),
        };
        if let Err(error) = ctx.hub.regression(&report) {
            eprintln!(
                "ignite: candidate {commit}: regression of {} not reported: {error}",
                check.check
            );
        }
    }
}
