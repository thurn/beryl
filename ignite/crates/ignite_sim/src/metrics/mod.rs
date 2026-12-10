//! The simulator's `metrics` part: the measures of a run, computed from its log over the measured
//! window, their spread over seeds, the comparison of two scenarios, and text and JSON reports.
//!
//! Assumptions: none yet. The contract stub measures nothing.

use serde::Serialize;

use crate::events::LogRow;
use crate::time::SimTime;

/// The measures of one run.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Metrics {
    /// Product tickets landed in the window.
    pub product_landed: u32,
}

/// One scenario's measures beside another's.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Comparison {
    pub base: Metrics,
    pub other: Metrics,
}

/// Measures the rows of `log` between `from` and `to`.
pub fn measure(_log: &[LogRow], _from: SimTime, _to: SimTime) -> Metrics {
    Metrics::default()
}

/// Sets `other` beside `base`.
pub fn compare(base: &Metrics, other: &Metrics) -> Comparison {
    Comparison {
        base: base.clone(),
        other: other.clone(),
    }
}

/// A report for a reader, with times in PT.
pub fn text(_metrics: &Metrics) -> String {
    String::new()
}

/// A report for a program.
pub fn json(metrics: &Metrics) -> String {
    serde_json::to_string(metrics).expect("metrics always serialize")
}
