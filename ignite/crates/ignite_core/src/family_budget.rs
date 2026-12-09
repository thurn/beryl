//! Each family's cost budget: what one landing's gate, or one tip round, should spend running
//! the family's checks, declared as `budget` in the family's manifest table (see "Declaring a
//! family" in `docs/ignite.md`).
//!
//! The budget only reports. A gate whose family spent past its budget prints a `budget` warning
//! line naming it, and a tip round keeps the same in its record, but neither refuses a landing
//! or holds `master`. Before it existed, nothing said when one family cost far more than it
//! should: on 2026-12-08 one family spent 653 s in one test-only landing, and another averaged
//! about six times the whole gate budget per landing, and nobody noticed until `master` was six
//! hours behind.
//!
//! What a family spent is the wall time and the instructions of its check commands. Its
//! listings and the builds it needs are not counted, as builds are outside the gate's budget
//! too. A machine whose operating system counts no instructions spends no billions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::budget::billions_text;
use crate::protocol::Usage;

/// A family's `budget` table, for example
/// `budget = { landing_billions = 500, landing_seconds = 120, tip_seconds = 600 }`. A limit left
/// out is not checked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyBudget {
    /// Billions of instructions the family's check commands should retire in one landing gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing_billions: Option<u64>,
    /// Seconds of wall time the family's check commands should run in one landing gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing_seconds: Option<u64>,
    /// Seconds of wall time the family's check commands should run in one tip round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_seconds: Option<u64>,
}

/// Where the spending happened, which picks the limits that apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// One landing gate: `landing_seconds` and `landing_billions`.
    Landing,
    /// One tip round: `tip_seconds`.
    Tip,
}

/// What one family's check commands spent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spent {
    /// Seconds of wall time, summed over the commands.
    pub seconds: f64,
    /// Billions of instructions retired by the commands and their descendants.
    pub billions: f64,
}

impl Spent {
    /// Adds one command's usage.
    pub fn add(&mut self, usage: &Usage) {
        self.seconds += usage.wall_s.max(0.0);
        #[allow(clippy::cast_precision_loss)]
        let billions = usage.instructions.map_or(0.0, |n| n as f64 / 1e9);
        self.billions += billions;
    }
}

/// A family that spent past its budget, with what it spent and each limit it passed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overrun {
    pub family: String,
    pub seconds: f64,
    pub billions: f64,
    /// The seconds limit it passed, if it passed one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds_limit: Option<u64>,
    /// The billions limit it passed, if it passed one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billions_limit: Option<u64>,
}

impl Overrun {
    /// `counts 653 s (budget 120 s)`, with the billions as well when it passed that limit.
    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if let Some(limit) = self.seconds_limit {
            parts.push(format!("{:.0} s (budget {limit} s)", self.seconds));
        }
        if let Some(limit) = self.billions_limit {
            #[allow(clippy::cast_precision_loss)]
            let limit = billions_text(limit as f64);
            parts.push(format!(
                "{} billion (budget {limit} billion)",
                billions_text(self.billions)
            ));
        }
        format!("{} {}", self.family, parts.join(" and "))
    }
}

/// The families in `spent` that passed a limit of their budget in `budgets` that applies at
/// `place`, by family name.
pub fn overruns<'a>(
    budgets: impl IntoIterator<Item = (&'a str, &'a FamilyBudget)>,
    spent: &BTreeMap<String, Spent>,
    place: Place,
) -> Vec<Overrun> {
    let passed = |limit: Option<u64>, used: f64| {
        #[allow(clippy::cast_precision_loss)]
        limit.filter(|limit| used > *limit as f64)
    };
    let mut found: Vec<Overrun> = budgets
        .into_iter()
        .filter_map(|(family, budget)| {
            let used = spent.get(family)?;
            let (seconds, billions) = match place {
                Place::Landing => (budget.landing_seconds, budget.landing_billions),
                Place::Tip => (budget.tip_seconds, None),
            };
            let seconds_limit = passed(seconds, used.seconds);
            let billions_limit = passed(billions, used.billions);
            (seconds_limit.is_some() || billions_limit.is_some()).then(|| Overrun {
                family: family.to_owned(),
                seconds: used.seconds,
                billions: used.billions,
                seconds_limit,
                billions_limit,
            })
        })
        .collect();
    found.sort_by(|a, b| a.family.cmp(&b.family));
    found
}

/// The warning that names every family in `overruns`, or `None` when there is none.
pub fn warning(overruns: &[Overrun]) -> Option<String> {
    if overruns.is_empty() {
        return None;
    }
    let named: Vec<String> = overruns.iter().map(Overrun::text).collect();
    let families = if overruns.len() == 1 {
        "family spent past its"
    } else {
        "families spent past their"
    };
    Some(format!(
        "{} {families} budget: {} (reported only; nothing is refused)",
        overruns.len(),
        named.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(wall_s: f64, billions: u64) -> Usage {
        Usage {
            wall_s,
            instructions: Some(billions * 1_000_000_000),
            ..Usage::default()
        }
    }

    /// A family past its landing seconds is named with what it spent; one within its budget,
    /// and one with no budget, are not; the tip's limit does not apply to a landing.
    #[test]
    fn only_the_limits_of_the_place_are_checked() {
        let slow = FamilyBudget {
            landing_seconds: Some(120),
            tip_seconds: Some(1_000),
            ..FamilyBudget::default()
        };
        let costly = FamilyBudget {
            landing_billions: Some(500),
            ..FamilyBudget::default()
        };
        let mut spent = BTreeMap::new();
        spent
            .entry("slow".to_owned())
            .or_insert_with(Spent::default)
            .add(&usage(653.0, 10));
        spent
            .entry("costly".to_owned())
            .or_insert_with(Spent::default)
            .add(&usage(5.0, 400));
        spent
            .entry("free".to_owned())
            .or_insert_with(Spent::default)
            .add(&usage(900.0, 9_000));
        let budgets = [("slow", &slow), ("costly", &costly)];

        let landing = overruns(budgets, &spent, Place::Landing);
        assert_eq!(landing.len(), 1);
        assert_eq!(landing[0].text(), "slow 653 s (budget 120 s)");
        assert!(overruns(budgets, &spent, Place::Tip).is_empty());

        spent.get_mut("costly").unwrap().add(&usage(1.0, 6_300));
        let both = overruns(budgets, &spent, Place::Landing);
        assert_eq!(
            warning(&both).unwrap(),
            "2 families spent past their budget: costly 6,700 billion (budget 500 billion), \
             slow 653 s (budget 120 s) (reported only; nothing is refused)"
        );
    }
}
