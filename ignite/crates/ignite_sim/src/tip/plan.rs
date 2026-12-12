//! What a round runs: each family's products, build flag and listing cost, each check's
//! platform and cost, the checks a round verifies, the split by the tip budget
//! (`ignite_core::tipround::select`) and the batches (`ignite_core::tipround::cut`).
//!
//! Assumptions:
//!
//! - **Replacements.** `checks.replace.<family>.cost` scales a check's run ([`cost`]) and every
//!   cost `tipround::select` reads for the family (the check's median and the family's median),
//!   so the tip's split and its runs agree. The share is the scenario's estimate.
//! - **Start-up.** A family's start-up in the split is its median recorded tip listing, the
//!   listing a round charges the family (`Catalog::listing`), so that the tip budget counts what
//!   the round charges. A family with no recorded listing has none.

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::budget::{Budget, DEFAULT_TIP_RATE};
use ignite_core::gate::{GateCheck, History};
use ignite_core::ids::CheckName;
use ignite_core::score::{BILLIONS_PER_CPU_SECOND, Cost};
use ignite_core::tipround::{self, TipCosts, ToRun};

use crate::builds::cache::ResultCache;
use crate::builds::inputs;
use crate::defects;
use crate::events::CommitId;
use crate::scenario::{StagePlace, StageRule};
use crate::snapshot::Snapshot;
use crate::state::{CheckBook, CheckRecord, State};
use crate::time::SimTime;

use super::Ran;

/// What the snapshot says about families and checks.
#[derive(Debug, Default)]
pub(super) struct Catalog {
    /// The products each family needs, from the manifests in force.
    needs: BTreeMap<String, Vec<String>>,
    /// Families declared `builds = true`.
    builds: BTreeSet<String>,
    /// Each family's median listing, in CPU seconds on one core.
    listing_s: BTreeMap<String, f64>,
    /// Each check's platform, `None` for a portable check.
    platforms: BTreeMap<String, Option<String>>,
    /// Each check's family, for a check the check book does not list.
    families: BTreeMap<String, String>,
    /// Checks with a `product` outcome in `fix_outcomes`: a recorded product catch.
    product_catch: BTreeSet<String>,
}

impl Catalog {
    pub(super) fn new(snapshot: &Snapshot) -> Self {
        let manifest = inputs::manifest_in_force(snapshot);
        let needs = manifest
            .families
            .iter()
            .map(|(name, f)| (name.clone(), f.family.needs.clone()))
            .collect();
        let builds = manifest
            .families
            .iter()
            .filter(|(_, f)| f.family.builds)
            .map(|(name, _)| name.clone())
            .collect();
        let mut spans: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for span in snapshot
            .tip_round_spans
            .iter()
            .filter(|s| s.phase == "listing")
        {
            spans
                .entry(span.family.clone())
                .or_default()
                .push((span.end_s - span.start_s).max(0.0));
        }
        let listing_s = spans
            .into_iter()
            .map(|(family, mut values)| {
                values.sort_by(f64::total_cmp);
                (family, values[values.len() / 2])
            })
            .collect();
        Catalog {
            needs,
            builds,
            listing_s,
            platforms: snapshot
                .checks
                .iter()
                .map(|c| (c.name.clone(), c.platform.clone()))
                .collect(),
            families: snapshot
                .checks
                .iter()
                .map(|c| (c.name.clone(), c.family.clone()))
                .collect(),
            product_catch: snapshot
                .fix_outcomes
                .iter()
                .filter(|o| o.outcome == "product")
                .map(|o| o.check_name.clone())
                .collect(),
        }
    }

    pub(super) fn family<'a>(&'a self, state: &'a State, check: &'a str) -> &'a str {
        state
            .checks
            .get(check)
            .map(|r| r.family.as_str())
            .or_else(|| self.families.get(check).map(String::as_str))
            .unwrap_or_else(|| check.split_once(':').map_or("", |(f, _)| f))
    }

    pub(super) fn needs(&self, family: &str) -> &[String] {
        self.needs.get(family).map_or(&[], Vec::as_slice)
    }

    pub(super) fn is_build(&self, family: &str) -> bool {
        self.builds.contains(family)
    }

    pub(super) fn listing(&self, family: &str) -> f64 {
        self.listing_s.get(family).copied().unwrap_or(0.0)
    }

    /// Whether a failure of `check` may be reverted for: it is protected or has a recorded
    /// product catch.
    pub(super) fn proven(&self, state: &State, check: &str) -> bool {
        self.product_catch.contains(check) || state.checks.get(check).is_some_and(|r| r.protected)
    }

    /// Whether a machine of `platform` runs `check`; a portable check runs anywhere.
    pub(super) fn runs_on(&self, check: &str, platform: &str, portable: bool) -> bool {
        match self.platforms.get(check).and_then(Option::as_deref) {
            Some(p) => p == platform,
            None => portable,
        }
    }

    /// The checks a round on `platform` verifies when nothing is cached, in name order, as the
    /// module header of `tip` says.
    pub(super) fn verifiable(&self, state: &State, platform: &str, portable: bool) -> Vec<String> {
        state
            .checks
            .iter()
            .filter(|(name, record)| {
                record.on
                    && self.runs_on(name, platform, portable)
                    && defects::runs(state, name, &record.family)
                    && !matches!(
                        state.scenario.stage.get(&record.family),
                        Some(StageRule::Every { .. } | StageRule::At(StagePlace::Off))
                    )
            })
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The checks among `checks` (none of them build checks) that run after `master` moves, as
    /// `tipround::select` splits them with the check book `frozen` over `areas`.
    pub(super) fn after(
        &self,
        frozen: &CheckBook,
        state: &State,
        checks: &[String],
        areas: &[String],
        ran: &BTreeMap<String, Ran>,
        start: SimTime,
    ) -> BTreeSet<String> {
        let mut names = Vec::new();
        let mut rechecks = Vec::new();
        for check in checks {
            let Ok(name) = check.parse::<CheckName>() else {
                continue; // A name the hub could not key runs before `master` moves.
            };
            if ran.get(check).is_some_and(|r| r.failing) {
                rechecks.push(name);
            } else {
                names.push(name);
            }
        }
        let regressions: BTreeSet<&str> =
            state.regressions.iter().map(|r| r.check.as_str()).collect();
        let to_run: Vec<ToRun<'_>> = names
            .iter()
            .map(|name| ToRun {
                check: name,
                portable: self
                    .platforms
                    .get(name.as_str())
                    .is_none_or(Option::is_none),
                eligible: !regressions.contains(name.as_str()),
                carried: false,
            })
            .collect();
        // Family figures are the same for every check of a family: computing them once per
        // family keeps a round linear in its checks (a family has up to about 2,000).
        let mut families: BTreeMap<&str, FamilyFigures> = BTreeMap::new();
        let scored: Vec<GateCheck> = names
            .iter()
            .filter_map(|name| {
                let record = frozen.get(name.as_str())?;
                let family = families
                    .entry(record.family.as_str())
                    .or_insert_with(|| FamilyFigures::new(frozen, state, &record.family, self));
                Some(scored(state, name, record, ran, family, areas))
            })
            .collect();
        let budget = Budget {
            threshold: 0.0,
            seconds: state.scenario.tip.billions / DEFAULT_TIP_RATE,
            rate: DEFAULT_TIP_RATE,
        };
        let recheck: Vec<&CheckName> = rechecks.iter().collect();
        tipround::select(
            &to_run,
            &recheck,
            areas,
            &scored,
            &budget,
            start.timestamp(),
            tipround::STALE_S,
        )
        .after
        .into_iter()
        .map(|name| name.as_str().to_owned())
        .collect()
    }
}

/// The checks of `verifiable` (in name order) a round at `commit` runs: those with no cached
/// result there, and those whose last verdict failed, which run again whatever the cache says.
/// At the newest commit, the usual case, it reads the cache's pending checks rather than asking
/// about each verifiable check.
pub(super) fn to_verify(
    verifiable: &[String],
    commit: CommitId,
    cache: &ResultCache,
    ran: &BTreeMap<String, Ran>,
) -> Vec<String> {
    let failing = |name: &String| ran.get(name).is_some_and(|r| r.failing);
    let Some(pending) = cache.pending(commit) else {
        return verifiable
            .iter()
            .filter(|name| failing(name) || !cache.cached(name, commit))
            .cloned()
            .collect();
    };
    let listed = |name: &&String| verifiable.binary_search(name).is_ok();
    let mut out: BTreeSet<&String> = pending.iter().filter(listed).collect();
    out.extend(
        ran.iter()
            .filter(|(_, r)| r.failing)
            .map(|(name, _)| name)
            .filter(listed),
    );
    out.into_iter().cloned().collect()
}

/// One run's CPU seconds on a machine of speed 1.0, under `checks.replace`.
pub(super) fn cost(state: &State, check: &str) -> f64 {
    let Some(record) = state.checks.get(check) else {
        return 0.0;
    };
    cpu_seconds(record.cost) * state.scenario.checks.cost_share(&record.family)
}

/// The checks of `family` that run at all, in name order.
pub(super) fn family_checks<'a>(
    state: &'a State,
    family: &'a str,
) -> impl Iterator<Item = String> + 'a {
    state
        .checks
        .family(family)
        .filter(move |(name, r)| r.on && defects::runs(state, name, family))
        .map(|(name, _)| name.clone())
}

/// What the gate's scorer reads of a check's family: its failure rate, median cost and
/// start-up, under `checks.replace`.
struct FamilyFigures {
    rate: f64,
    median_billions: f64,
    listing_s: f64,
}

impl FamilyFigures {
    fn new(frozen: &CheckBook, state: &State, family: &str, catalog: &Catalog) -> Self {
        let share = state.scenario.checks.cost_share(family);
        let (mut runs, mut failures, mut costs) = (0u64, 0u64, Vec::new());
        for (_, r) in frozen.family(family) {
            for area in r.areas.values() {
                runs += u64::from(area.runs);
                failures += u64::from(area.failures);
            }
            costs.push(r.cost.billions(BILLIONS_PER_CPU_SECOND) * share);
        }
        costs.sort_by(f64::total_cmp);
        FamilyFigures {
            rate: if runs == 0 {
                0.0
            } else {
                failures as f64 / runs as f64
            },
            median_billions: costs.get(costs.len() / 2).copied().unwrap_or(0.0),
            listing_s: catalog.listing(family),
        }
    }
}

/// `record` as the gate's scorer reads it, with its family's figures. Its history keeps only the
/// round's `areas`, the only ones `gate::plan` reads, so that a round with thousands of checks
/// does not copy every check's record of every area.
fn scored(
    state: &State,
    name: &CheckName,
    record: &CheckRecord,
    ran: &BTreeMap<String, Ran>,
    family: &FamilyFigures,
    areas: &[String],
) -> GateCheck {
    let share = state.scenario.checks.cost_share(&record.family);
    let placed = state.scenario.stage.get(&record.family);
    GateCheck {
        check: name.clone(),
        always: matches!(placed, Some(StageRule::At(StagePlace::Tip))),
        edited: false,
        inputs_changed: false,
        digest_changed: false,
        cached: false,
        history: (!record.areas.is_empty()).then(|| History {
            areas: areas
                .iter()
                .filter_map(|area| Some((area.clone(), *record.areas.get(area)?)))
                .collect(),
            median_cost: Cost::Billions(record.cost.billions(BILLIONS_PER_CPU_SECOND) * share),
        }),
        family_rate: family.rate,
        family_median_cost: Cost::Billions(family.median_billions),
        family_startup: Cost::CpuSeconds(family.listing_s),
        needs: Vec::new(),
        group: None,
        regression: None,
        held: matches!(placed, Some(StageRule::At(StagePlace::Post))),
        last_result: ran
            .get(name.as_str())
            .and_then(|r| r.at)
            .map(SimTime::timestamp),
    }
}

fn cpu_seconds(cost: Cost) -> f64 {
    cost.billions(BILLIONS_PER_CPU_SECOND) / BILLIONS_PER_CPU_SECOND
}

/// `checks` of one family cut into claims of about `[tip] claim_seconds`, as every machine
/// cuts them.
pub(super) fn batches(state: &State, checks: &[String]) -> Vec<Vec<String>> {
    let mut names: Vec<CheckName> = Vec::new();
    let mut out: Vec<Vec<String>> = Vec::new();
    for check in checks {
        match check.parse::<CheckName>() {
            Ok(name) => names.push(name),
            Err(_) => out.push(vec![check.clone()]),
        }
    }
    names.sort();
    let costs = TipCosts {
        claim_seconds: state.scenario.tip.claim_seconds,
        costs: names
            .iter()
            .map(|n| (n.as_str().to_owned(), cost(state, n.as_str())))
            .collect(),
    };
    out.extend(
        tipround::cut(&names, &costs)
            .into_iter()
            .map(|batch| batch.iter().map(|n| n.as_str().to_owned()).collect()),
    );
    out
}
