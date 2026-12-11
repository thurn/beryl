//! Spread over seeds and paired differences.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::Metrics;

/// The mean of a figure over seeds and its 5th to 95th percentile range.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Spread {
    pub unit: String,
    pub mean: f64,
    pub p05: f64,
    pub p95: f64,
}

/// The `p`-quantile of `sorted` (ascending), by linear interpolation between ranks.
fn quantile(sorted: &[f64], p: f64) -> f64 {
    match sorted.len() {
        0 => 0.0,
        1 => sorted[0],
        n => {
            let rank = p * (n - 1) as f64;
            let low = rank.floor() as usize;
            let high = rank.ceil() as usize;
            sorted[low] + (sorted[high] - sorted[low]) * (rank - low as f64)
        }
    }
}

fn summarize(unit: &str, mut values: Vec<f64>) -> Spread {
    values.sort_by(f64::total_cmp);
    let mean = if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    };
    Spread {
        unit: unit.to_owned(),
        mean,
        p05: quantile(&values, 0.05),
        p95: quantile(&values, 0.95),
    }
}

fn names(runs: &[Metrics]) -> BTreeSet<&str> {
    runs.iter()
        .flat_map(|m| m.figures.keys().map(String::as_str))
        .collect()
}

fn unit<'a>(runs: &'a [Metrics], name: &str) -> &'a str {
    runs.iter()
        .find_map(|m| m.figures.get(name))
        .map_or("count", |f| f.unit.as_str())
}

/// Every figure's spread over `runs`, one per seed. A seed without the figure counts zero.
pub fn spread(runs: &[Metrics]) -> BTreeMap<String, Spread> {
    names(runs)
        .into_iter()
        .map(|name| {
            let values = runs.iter().map(|m| m.get(name).unwrap_or(0.0)).collect();
            (name.to_owned(), summarize(unit(runs, name), values))
        })
        .collect()
}

/// The spread of `other - base` per seed, pairing the runs of the same seed (the same position).
pub fn compare(base: &[Metrics], other: &[Metrics]) -> BTreeMap<String, Spread> {
    let pairs: Vec<(&Metrics, &Metrics)> = base.iter().zip(other).collect();
    let mut all: BTreeSet<&str> = names(base);
    all.extend(names(other));
    all.into_iter()
        .map(|name| {
            let values = pairs
                .iter()
                .map(|(b, o)| o.get(name).unwrap_or(0.0) - b.get(name).unwrap_or(0.0))
                .collect();
            let unit = if base.is_empty() {
                unit(other, name)
            } else {
                unit(base, name)
            };
            (name.to_owned(), summarize(unit, values))
        })
        .collect()
}
