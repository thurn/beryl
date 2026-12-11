//! Scenarios: the policy a run simulates. A scenario file is TOML; every knob
//! has a default, and the defaults are today's policy, which `baseline.toml` in the simulator's
//! directory writes out with the `ignite.toml` setting each mirrors. The exceptions are
//! `[classify]`, whose lists name the repository's paths and labels, and `land.recheck_on_overlap`,
//! which names a check; both are empty here, so with no rule the classification marks nothing as
//! non-product and no check runs again on an overlap.
//!
//! Unknown keys are errors, so a misspelt knob in a file or a `--set` fails instead of silently
//! simulating the baseline.
//!
//! `[upkeep] freeze_after_hours` must be above zero, as Ignite's config parsing requires ("The
//! landings freeze" in `docs/ignite.md`); `"off"` is the way to never freeze. Ignite's ceiling
//! of 24 hours is not enforced, so that a scenario can ask what a longer wait would do.

mod knobs;
mod overrides;
mod sweep;

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub use knobs::{
    Cloud, CloudMode, Derived, FromSnapshot, LandMode, Limit, MachineOverride, MachineState, Never,
    OnFreeze, PostMaster, ReadyFloor, Replace, Report, RevertOn, StagePlace, StageRule, Supply,
    TipCores, YieldRate,
};
pub use overrides::{apply_set, parse_set};
pub use sweep::{Named, Sweep, sweep};

use crate::time::SimTime;

/// The start of the held-out window (RFC 3339), the days no parameter may be fitted on: the
/// calibration window ends here, and it is the default `[sim] fit_to`.
pub const HELD_OUT_FROM: &str = "2026-12-08T00:00:00-08:00";

/// Why a scenario could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioError(pub String);

impl fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ScenarioError {}

/// A whole scenario.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scenario {
    pub sim: Sim,
    pub classify: Classify,
    pub fleet: Fleet,
    pub workers: Workers,
    pub land: Land,
    pub tip: Tip,
    /// Where each family's checks run, by family name.
    pub stage: BTreeMap<String, StageRule>,
    pub checks: Checks,
    pub revert: Revert,
    pub upkeep: Upkeep,
    pub explore: Explore,
    pub world: WorldSettings,
    /// Settings that change during the window.
    pub change: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sim {
    /// Runs per scenario, each with its own seed.
    pub seeds: u32,
    pub supply: Supply,
    pub ready_floor: ReadyFloor,
    /// Start of the measured window (RFC 3339); earlier days of the snapshot warm up.
    pub from: String,
    pub to: String,
    /// End of the window every fitted parameter may read (RFC 3339): the snapshot's records from
    /// its warm-up start to here, and none after. It does not depend on `from` and `to`, so a run
    /// over the held-out days fits what a run over the calibration days does.
    pub fit_to: String,
}

impl Default for Sim {
    fn default() -> Self {
        Sim {
            seeds: 5,
            supply: Supply::Saturated,
            ready_floor: ReadyFloor::SlotsTimes(2.0),
            from: "2026-12-03T00:00:00-08:00".to_owned(),
            to: "2026-12-08T00:00:00-08:00".to_owned(),
            fit_to: HELD_OUT_FROM.to_owned(),
        }
    }
}

/// Which tickets count as product work.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Classify {
    pub not_product_labels: Vec<String>,
    pub not_product_label_prefixes: Vec<String>,
    /// Conventional Commits types whose landings are not product work.
    pub not_product_subjects: Vec<String>,
    pub product_paths: Vec<String>,
    pub not_product_paths: Vec<String>,
    pub test_path_regex: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fleet {
    /// Per-machine overrides, by machine name; a machine absent here is as in the snapshot.
    pub machine: BTreeMap<String, MachineOverride>,
    pub cloud: Cloud,
}

impl Default for Fleet {
    fn default() -> Self {
        Fleet {
            machine: BTreeMap::new(),
            cloud: Cloud::Mode(CloudMode::Snapshot),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Workers {
    /// Multiplies every recorded gap between a worker's commands.
    pub think_scale: f64,
}

impl Default for Workers {
    fn default() -> Self {
        Workers { think_scale: 1.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Land {
    pub mode: LandMode,
    pub report: Report,
    pub gate_seconds: f64,
    pub gate_threshold: f64,
    pub recheck_builds: bool,
    /// Checks that run again on a replayed landing whose commits touch a file the ticket also
    /// changed (`[land] recheck_on_overlap`).
    pub recheck_on_overlap: Vec<String>,
}

impl Default for Land {
    fn default() -> Self {
        Land {
            mode: LandMode::Verdict,
            report: Report::First,
            gate_seconds: 60.0,
            gate_threshold: 2.85e-4,
            recheck_builds: true,
            recheck_on_overlap: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tip {
    /// Billions of instructions of checks that run before `master` moves.
    pub billions: f64,
    pub claim_seconds: f64,
    pub tip_build_cores: TipCores,
    pub shared_builds: bool,
    pub post_master: PostMaster,
}

impl Default for Tip {
    fn default() -> Self {
        Tip {
            billions: 4600.0,
            claim_seconds: 60.0,
            tip_build_cores: TipCores::Derived(Derived::Derived),
            shared_builds: true,
            post_master: PostMaster::Run,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Checks {
    /// Check names or family globs to delete.
    pub delete: Vec<String>,
    /// Faster replacements, by family.
    pub replace: BTreeMap<String, Replace>,
}

impl Checks {
    /// What `family`'s checks cost under `replace`, as a share of their recorded cost: 1 for a
    /// family with no replacement. Used for the gate's selection and the tip's costs alike.
    pub fn cost_share(&self, family: &str) -> f64 {
        self.replace.get(family).and_then(|r| r.cost).unwrap_or(1.0)
    }

    /// What the builds `family` needs cost under `replace`, as a share of their recorded cost:
    /// 1 for a family with no replacement.
    pub fn build_share(&self, family: &str) -> f64 {
        self.replace
            .get(family)
            .and_then(|r| r.build_cost)
            .unwrap_or(1.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Revert {
    pub broken_build: bool,
    pub stall_minutes: Limit,
    pub replayed: bool,
    pub on_regression: RevertOn,
}

impl Default for Revert {
    fn default() -> Self {
        Revert {
            broken_build: true,
            stall_minutes: Limit::Value(120.0),
            replayed: true,
            on_regression: RevertOn::Never,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Upkeep {
    pub freeze_after_hours: Limit,
    pub justiciar_after_hours: Limit,
    pub master_mover_after_minutes: Limit,
    pub defer_unproven: bool,
    pub on_freeze: OnFreeze,
}

impl Default for Upkeep {
    fn default() -> Self {
        Upkeep {
            freeze_after_hours: Limit::Value(6.0),
            justiciar_after_hours: Limit::Value(2.0),
            master_mover_after_minutes: Limit::Off(Never::Off),
            defer_unproven: true,
            on_freeze: OnFreeze::Hold,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Explore {
    pub yield_per_cpu_hour: YieldRate,
}

impl Default for Explore {
    fn default() -> Self {
        Explore {
            yield_per_cpu_hour: YieldRate::Snapshot(FromSnapshot::Snapshot),
        }
    }
}

/// How the simulated machines are measured.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldSettings {
    /// Seconds between the readings of each running command's CPU use that the world hands the
    /// core scheduler, whose lending rules read them.
    pub sample_seconds: f64,
}

impl Default for WorldSettings {
    fn default() -> Self {
        WorldSettings {
            sample_seconds: 5.0,
        }
    }
}

/// Settings that changed during the window: `set` maps dotted keys to values, applied at `at`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub at: String,
    pub set: BTreeMap<String, toml::Value>,
}

impl Scenario {
    /// Parses a scenario from TOML text.
    pub fn parse(text: &str) -> Result<Self, ScenarioError> {
        let table: toml::Table = toml::from_str(text).map_err(|e| ScenarioError(e.to_string()))?;
        Self::from_table(table)
    }

    /// Reads a scenario file and applies `sets`, each `dotted.key=value`.
    pub fn load(path: &Path, sets: &[String]) -> Result<Self, ScenarioError> {
        let mut table = read_table(path)?;
        for set in sets {
            let (key, value) = parse_set(set)?;
            apply_set(&mut table, &key, value)?;
        }
        Self::from_table(table)
    }

    pub fn from_table(table: toml::Table) -> Result<Self, ScenarioError> {
        let scenario: Scenario = table
            .try_into()
            .map_err(|e: toml::de::Error| ScenarioError(e.to_string()))?;
        scenario.validate()?;
        Ok(scenario)
    }

    /// This scenario as a TOML table, which overrides edit.
    pub fn to_table(&self) -> toml::Table {
        toml::Table::try_from(self).expect("a scenario always serializes")
    }

    /// The measured window, `[sim] from` to `to`.
    pub fn window(&self) -> Result<(SimTime, SimTime), ScenarioError> {
        let parse = |text: &str| SimTime::parse(text).map_err(|e| ScenarioError(e.to_string()));
        Ok((parse(&self.sim.from)?, parse(&self.sim.to)?))
    }

    /// The end of the fit window, `[sim] fit_to`.
    pub fn fit_to(&self) -> Result<SimTime, ScenarioError> {
        SimTime::parse(&self.sim.fit_to).map_err(|e| ScenarioError(e.to_string()))
    }

    /// The `[[change]]` entries' moments with their indexes, in order of time (ties in file
    /// order).
    pub fn timeline(&self) -> Result<Vec<(SimTime, usize)>, ScenarioError> {
        let mut out = Vec::with_capacity(self.change.len());
        for (index, change) in self.change.iter().enumerate() {
            let at = SimTime::parse(&change.at).map_err(|e| ScenarioError(e.to_string()))?;
            out.push((at, index));
        }
        out.sort();
        Ok(out)
    }

    /// This scenario with the `[[change]]` at `index` applied.
    pub fn with_change(&self, index: usize) -> Result<Self, ScenarioError> {
        let change = self
            .change
            .get(index)
            .ok_or_else(|| ScenarioError(format!("no change at index {index}")))?;
        let mut table = self.to_table();
        for (key, value) in &change.set {
            apply_set(&mut table, key, value.clone())?;
        }
        Self::from_table(table)
    }

    fn validate(&self) -> Result<(), ScenarioError> {
        let (from, to) = self.window()?;
        if from >= to {
            return Err(ScenarioError(format!(
                "[sim] from ({}) is not before to ({})",
                self.sim.from, self.sim.to
            )));
        }
        // A run that starts in the held-out window is a validation of it: nothing may be fitted
        // on records at or after its start, or the replay would be fitted to its own answer.
        let fit_to = self.fit_to()?;
        let held_out = SimTime::parse(HELD_OUT_FROM).map_err(|e| ScenarioError(e.to_string()))?;
        if from >= held_out && fit_to > from {
            return Err(ScenarioError(format!(
                "[sim] fit_to ({}) is after from ({}), which starts in the held-out window",
                self.sim.fit_to, self.sim.from
            )));
        }
        self.timeline()?;
        // Apply every `[[change]]` in turn now, as the run will, so that a misspelt key or a
        // value of the wrong type fails at load and not partway through a run. Parsing without
        // `validate` keeps this from recursing.
        let mut table = self.to_table();
        for change in &self.change {
            for (key, value) in &change.set {
                apply_set(&mut table, key, value.clone())?;
            }
        }
        let _: Scenario = table
            .try_into()
            .map_err(|e: toml::de::Error| ScenarioError(format!("[[change]]: {e}")))?;
        // Ignite's config parsing rejects zero and negative values of `freeze_after_hours`; a
        // zero would freeze at the first pass after any landing.
        if let Some(h) = self.upkeep.freeze_after_hours.value()
            && !(h.is_finite() && h > 0.0)
        {
            return Err(ScenarioError(format!(
                "[upkeep] freeze_after_hours ({h}) is not a positive number of hours; use \"off\" to never freeze"
            )));
        }
        let sample = self.world.sample_seconds;
        if !(sample.is_finite() && sample > 0.0) {
            return Err(ScenarioError(format!(
                "[world] sample_seconds ({sample}) is not a positive number of seconds"
            )));
        }
        Ok(())
    }
}

pub(crate) fn read_table(path: &Path) -> Result<toml::Table, ScenarioError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| ScenarioError(format!("{}: {e}", path.display())))?;
    toml::from_str(&text).map_err(|e| ScenarioError(format!("{}: {e}", path.display())))
}
