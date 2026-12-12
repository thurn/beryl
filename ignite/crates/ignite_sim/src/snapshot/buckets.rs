//! Fast mode (`--fast`): a snapshot whose checks are replaced by a few buckets per family.
//!
//! A snapshot can hold hundreds of thousands of checks (286,350 in 103 families for the two weeks
//! to 2026-12-10), and every gate and tip round visits the checks it might run, so a run models
//! each one at a cost of about 95 seconds of wall time per simulated day. Fast mode rewrites the
//! snapshot once, before a run, so that every part runs unchanged on far fewer checks.
//!
//! Assumptions, each a simplification that per-check runs do not make:
//!
//! - Checks are grouped by family, kind, platform, cost unit, protection and their state at the
//!   start of the warm-up. A group of more than [`BUCKETS`] checks is sorted by median cost and
//!   cut into [`BUCKETS`] buckets of nearly equal counts; a smaller group keeps its checks.
//! - A bucket is one check that runs all its members: its median cost is the sum of theirs, and a
//!   gate or tip round picks or skips it whole. So a gate budget is spent in coarser steps.
//! - A bucket's runs on a day, or after changes to an area, are the mean of its members' runs
//!   (at least 1 when any ran), and its failures are the sum of theirs, at most its runs. So a
//!   family's share of affected checks, as runs over rounds times checks, stays about the same,
//!   and a bucket fails or flakes about as often as any one of its members does.
//! - A failure, flake, regression, fix outcome or revert of a member is one of its bucket, and a
//!   command's failures of several members of one bucket are one failure.
//! - Check state changes are dropped: the state at the warm-up's start goes in the bucket's
//!   `state`, which is what the run reads when a check has no changes.
//!
//! A question about one check (`ablate --checks`) needs per-check runs, so fast mode refuses it.

use std::collections::{BTreeMap, BTreeSet};

use super::{Check, CheckArea, CheckDay, Failure, Snapshot};
use crate::time::SimTime;

/// The most buckets a group of checks becomes.
pub const BUCKETS: usize = 8;

/// The group a check belongs to: checks are only bucketed with checks that agree on all of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Group {
    family: String,
    kind: String,
    platform: Option<String>,
    unit: String,
    protected: bool,
    state: String,
}

/// What [`bucket`] did, for the run's stderr line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bucketed {
    pub checks: usize,
    pub units: usize,
}

/// Replaces `snapshot`'s checks by buckets, as the module header says.
pub fn bucket(snapshot: &mut Snapshot) -> Bucketed {
    let checks = snapshot.checks.len();
    let states = start_states(snapshot);
    let mut groups: BTreeMap<Group, Vec<Check>> = BTreeMap::new();
    for check in std::mem::take(&mut snapshot.checks) {
        let state = states
            .get(&check.name)
            .cloned()
            .unwrap_or_else(|| check.state.clone());
        let group = Group {
            family: check.family.clone(),
            kind: check.kind.clone(),
            platform: check.platform.clone(),
            unit: check.unit.clone(),
            protected: check.protected,
            state,
        };
        groups.entry(group).or_default().push(check);
    }
    // Each member's bucket, and each bucket's member count.
    let mut to: BTreeMap<String, String> = BTreeMap::new();
    let mut size: BTreeMap<String, usize> = BTreeMap::new();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    for (group, mut members) in groups {
        if members.len() <= BUCKETS {
            for mut check in members {
                check.state.clone_from(&group.state);
                to.insert(check.name.clone(), check.name.clone());
                size.insert(check.name.clone(), 1);
                snapshot.checks.push(check);
            }
            continue;
        }
        members.sort_by(|a, b| {
            let cost = |c: &Check| c.median_cost.unwrap_or(0.0);
            cost(a)
                .total_cmp(&cost(b))
                .then_with(|| a.name.cmp(&b.name))
        });
        let n = index.entry(group.family.clone()).or_default();
        let total = members.len();
        for k in 0..BUCKETS {
            let chunk = &members[k * total / BUCKETS..(k + 1) * total / BUCKETS];
            let name = format!("{}#bucket-{}-{k}", group.family, *n);
            for m in chunk {
                to.insert(m.name.clone(), name.clone());
            }
            size.insert(name.clone(), chunk.len());
            let costs: Vec<f64> = chunk.iter().filter_map(|c| c.median_cost).collect();
            snapshot.checks.push(Check {
                name,
                family: group.family.clone(),
                kind: group.kind.clone(),
                platform: group.platform.clone(),
                state: group.state.clone(),
                median_cost: (!costs.is_empty()).then(|| costs.iter().sum()),
                unit: group.unit.clone(),
                protected: group.protected,
            });
        }
        *n += 1;
    }
    rename_references(snapshot, &to);
    snapshot.check_days = merge_days(&snapshot.check_days, &to, &size);
    snapshot.check_areas = merge_areas(&snapshot.check_areas, &to, &size);
    Bucketed {
        checks,
        units: snapshot.checks.len(),
    }
}

/// Points every row that names a member at its bucket instead.
fn rename_references(snapshot: &mut Snapshot, to: &BTreeMap<String, String>) {
    let rename = |name: &mut String| {
        if let Some(b) = to.get(name.as_str()) {
            name.clone_from(b);
        }
    };
    snapshot.check_states.clear();
    let mut seen: BTreeSet<(i64, String)> = BTreeSet::new();
    let failures: Vec<Failure> = std::mem::take(&mut snapshot.failures)
        .into_iter()
        .filter_map(|mut f| {
            rename(&mut f.check_name);
            seen.insert((f.command, f.check_name.clone())).then_some(f)
        })
        .collect();
    snapshot.failures = failures;
    for f in &mut snapshot.flakes {
        rename(&mut f.check_name);
    }
    for r in &mut snapshot.regressions {
        rename(&mut r.check_name);
    }
    for f in &mut snapshot.fix_outcomes {
        rename(&mut f.check_name);
    }
    for r in &mut snapshot.reverts {
        if let Some(name) = &mut r.check_name {
            rename(name);
        }
    }
    for t in &mut snapshot.tip_costs {
        let mut costs: BTreeMap<String, f64> = BTreeMap::new();
        for (mut name, s) in std::mem::take(&mut t.costs) {
            rename(&mut name);
            *costs.entry(name).or_default() += s;
        }
        t.costs = costs;
    }
}

/// Each check's state at the warm-up's start, as `sim::check_book` reads it from the changes.
fn start_states(snapshot: &Snapshot) -> BTreeMap<String, String> {
    let start = SimTime::from_timestamp(snapshot.meta.warmup_from);
    let mut changes: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for c in &snapshot.check_states {
        changes.entry(c.check_name.as_str()).or_default().push(c);
    }
    changes
        .into_iter()
        .filter_map(|(name, mut list)| {
            list.sort_by_key(|c| SimTime::from_timestamp(c.at));
            let state = list
                .iter()
                .rev()
                .find(|c| SimTime::from_timestamp(c.at) <= start)
                .map(|c| c.state.clone())
                .or_else(|| list.first().map(|c| c.previous.clone()))?;
            Some((name.to_owned(), state))
        })
        .collect()
}

/// A bucket's runs from the sum of its members': their mean, at least 1 when any ran.
fn mean_runs(sum: u64, members: usize) -> u32 {
    if sum == 0 {
        return 0;
    }
    let mean = sum.div_ceil(members.max(1) as u64);
    u32::try_from(mean.max(1)).unwrap_or(u32::MAX)
}

fn merge_days(
    days: &[CheckDay],
    to: &BTreeMap<String, String>,
    size: &BTreeMap<String, usize>,
) -> Vec<CheckDay> {
    let mut sums: BTreeMap<(String, String, String), (u64, u64, f64)> = BTreeMap::new();
    for d in days {
        let name = to.get(&d.check_name).unwrap_or(&d.check_name).clone();
        let e = sums
            .entry((d.day.clone(), name, d.stage.clone()))
            .or_default();
        e.0 += u64::from(d.runs);
        e.1 += u64::from(d.failures);
        e.2 += d.cpu_s;
    }
    sums.into_iter()
        .map(|((day, check_name, stage), (runs, failures, cpu_s))| {
            let runs = mean_runs(runs, size.get(&check_name).copied().unwrap_or(1));
            CheckDay {
                day,
                check_name,
                stage,
                runs,
                failures: u32::try_from(failures).unwrap_or(u32::MAX).min(runs),
                cpu_s,
            }
        })
        .collect()
}

fn merge_areas(
    areas: &[CheckArea],
    to: &BTreeMap<String, String>,
    size: &BTreeMap<String, usize>,
) -> Vec<CheckArea> {
    let mut out: Vec<CheckArea> = areas
        .iter()
        .filter(|a| a.check_name.is_none())
        .cloned()
        .collect();
    let mut sums: BTreeMap<(String, String, String), (u64, u64, u32)> = BTreeMap::new();
    for a in areas {
        let Some(name) = &a.check_name else { continue };
        let name = to.get(name).unwrap_or(name).clone();
        let e = sums
            .entry((name, a.family.clone(), a.area.clone()))
            .or_default();
        e.0 += u64::from(a.runs);
        e.1 += u64::from(a.failures);
        e.2 = e.2.max(a.checks);
    }
    out.extend(
        sums.into_iter()
            .map(|((name, family, area), (runs, failures, checks))| {
                let runs = mean_runs(runs, size.get(&name).copied().unwrap_or(1));
                CheckArea {
                    check_name: Some(name),
                    family,
                    area,
                    runs,
                    failures: u32::try_from(failures).unwrap_or(u32::MAX).min(runs),
                    checks,
                }
            }),
    );
    out
}
