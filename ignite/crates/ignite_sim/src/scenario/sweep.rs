//! Sweep files: a base scenario and axes of values for dotted keys. A sweep is the product of
//! its axes, the first axis outermost, each point named by its settings.

use std::path::Path;

use serde::Deserialize;

use super::{Scenario, ScenarioError, apply_set, read_table};

/// A sweep file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    /// The base scenario, relative to the sweep file.
    pub base: String,
    #[serde(default)]
    pub axis: Vec<Axis>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    pub key: String,
    pub values: Vec<toml::Value>,
}

/// One scenario of a sweep.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    /// `key=value` for each axis, joined by spaces; `base` for a sweep with no axes.
    pub name: String,
    pub scenario: Scenario,
}

/// Reads the sweep file at `path` and returns every scenario of its grid.
pub fn sweep(path: &Path) -> Result<Vec<Named>, ScenarioError> {
    let sweep: Sweep = read_table(path)?
        .try_into()
        .map_err(|e: toml::de::Error| ScenarioError(format!("{}: {e}", path.display())))?;
    let base_path = path.parent().unwrap_or(Path::new(".")).join(&sweep.base);
    let base = read_table(&base_path)?;
    let mut points: Vec<(Vec<String>, toml::Table)> = vec![(Vec::new(), base)];
    for axis in &sweep.axis {
        if axis.values.is_empty() {
            return Err(ScenarioError(format!("axis {} has no values", axis.key)));
        }
        let mut next = Vec::with_capacity(points.len() * axis.values.len());
        for (names, table) in &points {
            for value in &axis.values {
                let mut table = table.clone();
                apply_set(&mut table, &axis.key, value.clone())?;
                let mut names = names.clone();
                names.push(format!("{}={value}", axis.key));
                next.push((names, table));
            }
        }
        points = next;
    }
    points
        .into_iter()
        .map(|(names, table)| {
            let name = if names.is_empty() {
                "base".to_owned()
            } else {
                names.join(" ")
            };
            match Scenario::from_table(table) {
                Ok(scenario) => Ok(Named { name, scenario }),
                Err(e) => Err(ScenarioError(format!("{name}: {e}"))),
            }
        })
        .collect()
}
