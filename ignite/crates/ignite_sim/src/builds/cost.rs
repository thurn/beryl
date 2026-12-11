//! What a build of each product costs: a cold build's CPU seconds, and a warm build's
//! `a_P + k_P * n` for a tree `n` relevant landings behind, fitted from the snapshot's history.
//!
//! Assumptions:
//!
//! - **Fit window.** Only builds that started from the snapshot's warm-up start to `sim.fit_to`
//!   (the end of the calibration window by default) are read, whatever window a run measures.
//! - **CPU seconds are scaled to a machine of speed 1.0** by multiplying a record's CPU seconds
//!   by its machine's `speed`, since the world part runs `cpu_s` of work at `speed` CPU seconds
//!   per core-second.
//! - **Cold cost** is the median CPU of the product's builds that rebuilt more than 90% of their
//!   compile units, on machines of the tree's kind (`fleet` or `cloud`). With no such build on
//!   that kind, the median over every kind is used, then the median over every product's cold
//!   builds. A product with no cold build anywhere has a cold cost of 0 and so builds for free:
//!   it never ran in the window.
//! - **The fit's samples** are builds whose tree built the same product before, at a commit on
//!   `staging`'s recorded order (the `tips` table by first seen), with `n` the number of
//!   `staging` commits after that one up to the build's commit whose ticket's files touch an
//!   input of the product. A commit's files are those of the ticket that landed it, since the
//!   snapshot records files per ticket. A build at an unknown commit, or behind its tree's last
//!   build, is no sample. Least squares gives `a_P` and `k_P`; with no spread in `n`, `k_P` is 0
//!   and `a_P` the mean.
//! - **Pooled fit.** A product with fewer than [`MIN_SAMPLES`] samples uses the fit over every
//!   product's samples together.
//! - **Parallelism** of a build is the median of the product's recorded `cpu_s / wall_s`, or of
//!   every product's when it has none, or 1 core when nothing is recorded.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ignite_core::inputs::ChangedPaths;

use super::inputs::Inputs;
use crate::snapshot::Snapshot;
use crate::time::SimTime;

/// The fewest samples a product's own fit needs; fewer use the pooled fit.
pub const MIN_SAMPLES: usize = 10;

/// The share of compile units rebuilt above which a build counts as cold.
const COLD_SHARE: f64 = 0.9;

/// A warm build's cost: `a + k * n` CPU seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fit {
    pub a: f64,
    pub k: f64,
    /// The product's own samples.
    pub samples: usize,
    /// Whether `a` and `k` come from the pooled fit.
    pub pooled: bool,
}

/// Every product's fitted costs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuildCosts {
    pub fits: BTreeMap<String, Fit>,
    /// Cold cost by product and machine kind.
    pub cold: BTreeMap<(String, String), f64>,
    /// Cold cost by product, over every kind.
    pub cold_any: BTreeMap<String, f64>,
    /// Cold cost over every product.
    pub cold_pooled: f64,
    pub pooled: Fit,
    pub parallel: BTreeMap<String, f64>,
    pub parallel_pooled: f64,
}

impl BuildCosts {
    /// The cold cost of `product` on a machine of `kind`.
    pub fn cold(&self, product: &str, kind: &str) -> f64 {
        self.cold
            .get(&(product.to_owned(), kind.to_owned()))
            .or_else(|| self.cold_any.get(product))
            .copied()
            .unwrap_or(self.cold_pooled)
    }

    /// The cost of building `product` on a machine of `kind` in a tree that last built it
    /// `behind` relevant landings ago (`None`: never), capped at the cold cost.
    pub fn cost(&self, product: &str, kind: &str, behind: Option<u32>) -> f64 {
        let cold = self.cold(product, kind);
        let Some(n) = behind else {
            return cold;
        };
        let fit = self.fits.get(product).copied().unwrap_or(self.pooled);
        (fit.a + fit.k * f64::from(n)).clamp(0.0, cold)
    }

    pub fn parallel(&self, product: &str) -> f64 {
        self.parallel
            .get(product)
            .copied()
            .unwrap_or(self.parallel_pooled)
    }

    /// One line per product: its `a_P`, `k_P`, samples and cold cost.
    pub fn explain(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "build costs (pooled: a {:.1} s, k {:.2} s per landing, {} samples):",
            self.pooled.a, self.pooled.k, self.pooled.samples
        );
        for (product, fit) in &self.fits {
            let _ = writeln!(
                out,
                "  {product}: a {:.1} s, k {:.2} s per landing, {} samples{}, cold {:.0} s, {:.1} cores",
                fit.a,
                fit.k,
                fit.samples,
                if fit.pooled { " (pooled fit)" } else { "" },
                self.cold_any
                    .get(product)
                    .copied()
                    .unwrap_or(self.cold_pooled),
                self.parallel(product),
            );
        }
        out
    }
}

/// One build record with what the fit reads.
struct Record<'a> {
    product: &'a str,
    machine: &'a str,
    tree: Option<&'a str>,
    commit: Option<&'a str>,
    started: SimTime,
    cpu_s: f64,
    wall_s: f64,
    cold: bool,
}

/// Fits every product's costs from the builds that started in `window`, with the manifests of
/// `snapshot` in force.
pub fn fit_build_costs(snapshot: &Snapshot, window: (SimTime, SimTime)) -> BuildCosts {
    fit_with(snapshot, &Inputs::from_snapshot(snapshot), window)
}

/// As [`fit_build_costs`], with the inputs given.
pub fn fit_with(snapshot: &Snapshot, inputs: &Inputs, window: (SimTime, SimTime)) -> BuildCosts {
    let speed: BTreeMap<&str, f64> = snapshot
        .machines
        .iter()
        .map(|m| (m.name.as_str(), m.speed))
        .collect();
    let kind: BTreeMap<&str, &str> = snapshot
        .machines
        .iter()
        .map(|m| (m.name.as_str(), m.kind.as_str()))
        .collect();
    let units: BTreeMap<i64, (u32, u32)> = snapshot
        .builds
        .iter()
        .map(|b| (b.command, (b.units, b.rebuilt)))
        .collect();
    let mut records: Vec<Record> = snapshot
        .commands
        .iter()
        .filter(|c| c.verb == "build")
        .filter_map(|c| {
            let started = SimTime::from_timestamp(c.started);
            if started < window.0 || started >= window.1 {
                return None;
            }
            let (all, rebuilt) = units.get(&c.id).copied().unwrap_or((0, 0));
            let scale = speed.get(c.machine.as_str()).copied().unwrap_or(1.0);
            Some(Record {
                product: c.family.as_deref()?,
                machine: &c.machine,
                tree: c.tree.as_deref(),
                commit: c.commit_sha.as_deref(),
                started,
                cpu_s: c.cpu_s * scale,
                wall_s: c.wall_s,
                cold: all > 0 && f64::from(rebuilt) > COLD_SHARE * f64::from(all),
            })
        })
        .collect();
    records.sort_by_key(|r| (r.started, r.machine, r.tree));

    let mut costs = BuildCosts::default();
    let mut cold: BTreeMap<(String, String), Vec<f64>> = BTreeMap::new();
    let mut cold_any: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut parallel: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for r in &records {
        if r.cold {
            let k = kind.get(r.machine).copied().unwrap_or("fleet");
            cold.entry((r.product.to_owned(), k.to_owned()))
                .or_default()
                .push(r.cpu_s);
            cold_any
                .entry(r.product.to_owned())
                .or_default()
                .push(r.cpu_s);
        }
        if r.wall_s > 0.0 {
            parallel
                .entry(r.product.to_owned())
                .or_default()
                .push(r.cpu_s / r.wall_s);
        }
    }
    costs.cold_pooled = median(cold_any.values().flatten().copied().collect());
    costs.parallel_pooled = {
        let all: Vec<f64> = parallel.values().flatten().copied().collect();
        if all.is_empty() { 1.0 } else { median(all) }
    };
    costs.cold = cold.into_iter().map(|(k, v)| (k, median(v))).collect();
    costs.cold_any = cold_any.into_iter().map(|(k, v)| (k, median(v))).collect();
    costs.parallel = parallel.into_iter().map(|(k, v)| (k, median(v))).collect();

    let samples = samples(snapshot, inputs, &records);
    let pooled: Vec<(f64, f64)> = samples.values().flatten().copied().collect();
    costs.pooled = least_squares(&pooled);
    let mut products: Vec<&str> = records.iter().map(|r| r.product).collect();
    products.sort_unstable();
    products.dedup();
    for product in products {
        let own = samples.get(product).map_or(&[][..], Vec::as_slice);
        let fit = if own.len() < MIN_SAMPLES {
            Fit {
                samples: own.len(),
                pooled: true,
                ..costs.pooled
            }
        } else {
            least_squares(own)
        };
        costs.fits.insert(product.to_owned(), fit);
    }
    costs
}

/// Each product's warm samples, as `(n, cpu_s)`, as the module header says.
fn samples<'a>(
    snapshot: &Snapshot,
    inputs: &Inputs,
    records: &[Record<'a>],
) -> BTreeMap<&'a str, Vec<(f64, f64)>> {
    let mut tips: Vec<_> = snapshot.tips.iter().collect();
    tips.sort_by_key(|t| t.seen);
    let index: BTreeMap<&str, usize> = tips
        .iter()
        .enumerate()
        .map(|(i, t)| (t.commit_sha.as_str(), i))
        .collect();
    let files: BTreeMap<&str, &[String]> = snapshot
        .tickets
        .iter()
        .flat_map(|t| t.commits.iter().map(|c| (c.as_str(), t.files.as_slice())))
        .collect();
    let changed: Vec<ChangedPaths> = tips
        .iter()
        .map(|t| ChangedPaths::new(files.get(t.commit_sha.as_str()).copied().unwrap_or(&[])))
        .collect();

    let mut last: BTreeMap<(&str, &str, &str), usize> = BTreeMap::new();
    let mut out: BTreeMap<&str, Vec<(f64, f64)>> = BTreeMap::new();
    for r in records {
        let (Some(tree), Some(at)) = (r.tree, r.commit.and_then(|c| index.get(c).copied())) else {
            continue;
        };
        let key = (r.machine, tree, r.product);
        if let Some(before) = last.insert(key, at)
            && before <= at
        {
            let n = changed[before + 1..=at]
                .iter()
                .filter(|c| inputs.product_touched(r.product, c))
                .count();
            out.entry(r.product).or_default().push((n as f64, r.cpu_s));
        }
    }
    out
}

/// The least-squares line through `points` (`(n, cpu_s)`).
pub fn least_squares(points: &[(f64, f64)]) -> Fit {
    let count = points.len();
    if count == 0 {
        return Fit::default();
    }
    let len = count as f64;
    let mean_n = points.iter().map(|p| p.0).sum::<f64>() / len;
    let mean_y = points.iter().map(|p| p.1).sum::<f64>() / len;
    let var: f64 = points.iter().map(|p| (p.0 - mean_n).powi(2)).sum();
    let cov: f64 = points.iter().map(|p| (p.0 - mean_n) * (p.1 - mean_y)).sum();
    let k = if var > 0.0 { cov / var } else { 0.0 };
    Fit {
        a: mean_y - k * mean_n,
        k,
        samples: count,
        pooled: false,
    }
}

/// The median of `values`, or 0 for none.
fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len().is_multiple_of(2) {
        f64::midpoint(values[mid - 1], values[mid])
    } else {
        values[mid]
    }
}
