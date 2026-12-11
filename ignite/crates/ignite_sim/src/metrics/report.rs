//! Text and JSON reports: one table per section with a unit on every column, and one JSON
//! object with the same figures. Times are PT.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::Serialize;

use super::Metrics;
use super::stats::{Spread, compare, spread};
use crate::time::SimTime;

/// One scenario's figures over its seeds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub name: String,
    pub seeds: usize,
    /// True when `master_floor_met` is below 100%: the scenario moved `master` on less test
    /// execution than `[tip] billions` asks for, and every table marks it.
    pub below_floor: bool,
    pub figures: BTreeMap<String, Spread>,
}

/// Several scenarios side by side, and each later one's paired differences from the first.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    /// The measured window, in PT.
    pub window: (String, String),
    pub scenarios: Vec<Summary>,
    /// `other - first`, per seed, for each scenario after the first.
    pub paired: Vec<Summary>,
}

impl Report {
    /// `runs` is each scenario's name and its metrics per seed, in seed order.
    pub fn new(from: SimTime, to: SimTime, runs: &[(String, Vec<Metrics>)]) -> Report {
        let scenarios: Vec<Summary> = runs
            .iter()
            .map(|(name, seeds)| {
                let figures = spread(seeds);
                let below_floor = figures
                    .get("master.floor_met")
                    .is_some_and(|f| f.mean < 1.0 - 1e-9);
                Summary {
                    name: name.clone(),
                    seeds: seeds.len(),
                    below_floor,
                    figures,
                }
            })
            .collect();
        let paired = match runs.split_first() {
            Some(((base_name, base), rest)) => rest
                .iter()
                .zip(scenarios.iter().skip(1))
                .map(|((name, seeds), own)| Summary {
                    name: format!("{name} - {base_name}"),
                    seeds: seeds.len().min(base.len()),
                    below_floor: own.below_floor || scenarios[0].below_floor,
                    figures: compare(base, seeds),
                })
                .collect(),
            None => Vec::new(),
        };
        Report {
            window: (from.pt(), to.pt()),
            scenarios,
            paired,
        }
    }

    pub fn json(&self) -> String {
        serde_json::to_string(self).expect("a report always serializes")
    }

    pub fn text(&self) -> String {
        let mut out = format!("window {} to {}\n", self.window.0, self.window.1);
        let sections = sections(self);
        for section in sections {
            write_table(&mut out, self, &section, false);
        }
        if !self.paired.is_empty() {
            for section in sections_of(self.paired.iter()) {
                write_table(&mut out, self, &section, true);
            }
        }
        out
    }
}

/// A figure's text: three decimals, which is what the JSON's value rounds to.
pub fn number(x: f64) -> String {
    format!("{x:.3}")
}

fn sections(report: &Report) -> Vec<String> {
    sections_of(report.scenarios.iter())
}

fn sections_of<'a>(summaries: impl Iterator<Item = &'a Summary>) -> Vec<String> {
    let mut names: Vec<String> = summaries
        .flat_map(|s| s.figures.keys())
        .filter_map(|k| k.split('.').next().map(str::to_owned))
        .collect();
    names.sort_by_key(|n| {
        [
            "throughput",
            "latency",
            "master",
            "defects",
            "repair",
            "cpu",
            "workers",
        ]
        .iter()
        .position(|s| s == n)
        .unwrap_or(usize::MAX)
    });
    names.dedup();
    names
}

fn write_table(out: &mut String, report: &Report, section: &str, paired: bool) {
    let summaries = if paired {
        &report.paired
    } else {
        &report.scenarios
    };
    let prefix = format!("{section}.");
    let mut keys: Vec<&String> = summaries
        .iter()
        .flat_map(|s| s.figures.keys())
        .filter(|k| k.starts_with(&prefix))
        .collect();
    keys.sort();
    keys.dedup();
    if keys.is_empty() {
        return;
    }
    let _ = writeln!(
        out,
        "\n{section}{}",
        if paired {
            " (difference from the first scenario, per seed)"
        } else {
            ""
        }
    );
    let marked = |s: &Summary| {
        if s.below_floor {
            format!("{}*", s.name)
        } else {
            s.name.clone()
        }
    };
    let _ = write!(out, "{:<52} {:<13}", "figure", "unit");
    for s in summaries {
        let _ = write!(out, " {:>38}", format!("{} mean [p05, p95]", marked(s)));
    }
    out.push('\n');
    for key in keys {
        let unit = summaries
            .iter()
            .find_map(|s| s.figures.get(key))
            .map_or("", |f| f.unit.as_str());
        let _ = write!(out, "{:<52} {:<13}", &key[prefix.len()..], unit);
        for s in summaries {
            let cell = s.figures.get(key).map_or_else(
                || "-".to_owned(),
                |f| format!("{} [{}, {}]", number(f.mean), number(f.p05), number(f.p95)),
            );
            let _ = write!(out, " {cell:>38}");
        }
        out.push('\n');
    }
    if summaries.iter().any(|s| s.below_floor) {
        out.push_str("* master moved on less test execution than `tip.billions` asks for in some moves (master.floor_met below 100%)\n");
    }
}

/// A report of one run (one seed) of an unnamed scenario, for a reader.
pub fn text(metrics: &Metrics) -> String {
    one(metrics).text()
}

/// A report of one run (one seed) of an unnamed scenario, for a program.
pub fn json(metrics: &Metrics) -> String {
    one(metrics).json()
}

fn one(metrics: &Metrics) -> Report {
    let start = SimTime::default();
    Report::new(start, start, &[("run".to_owned(), vec![metrics.clone()])])
}
