//! Fleet policy stored by the hub and the messages that carry it to operators and daemons.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use serde::{Deserialize, Serialize};

use crate::capacity::CapacityReport;
use crate::config::Os;
use crate::ids::MachineId;
use crate::plan_usage::{DEFAULT_HOLD_PERCENT, Hold};
use crate::shares::Source;
use crate::time::Timestamp;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetSettings {
    pub version: u64,
    pub machines: BTreeMap<String, MachineSetting>,
    pub providers: BTreeMap<String, ProviderSetting>,
    /// Omitted by older fleet clients. Their writes leave these settings in place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allocations: Option<Allocations>,
    /// Whether cloud sessions start and how many may be open; see [`FleetSettings::cloud`].
    /// Omitted by older fleet clients and in rows stored before it existed. Their writes leave
    /// the stored policy in place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<CloudPolicy>,
    /// Whether hub upkeep freezes ordinary landings when `master` falls behind `staging`.
    /// Omitted by older fleet clients and in rows stored before it existed; defaults to true.
    /// Only a person's session (never a `cli-*` worker) may change this setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_landings: Option<bool>,
}

/// Whether dispatch starts cloud sessions, and how many may be open at once. A session is open
/// from its reservation until its token is revoked. `enabled` and `max_sessions` govern Claude
/// sessions only (off with a cap of 1 until the operator turns it on; on with a cap of 0 starts
/// nothing). `codex_sessions` caps how many Codex Cloud sessions dispatch keeps open (0 by
/// default). Automatic Codex dispatch also needs the `codex` provider switched on with a
/// positive share (or a `provider:codex` pin on the ticket) and no usage hold on it, as for a
/// local codex worker; it does not depend on `enabled` or `max_sessions`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CloudPolicy {
    pub enabled: bool,
    pub max_sessions: u32,
    pub codex_sessions: u32,
}

impl Default for CloudPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            max_sessions: 1,
            codex_sessions: 0,
        }
    }
}

/// The most cloud sessions the policy may allow at once.
pub const MAX_CLOUD_SESSIONS: u32 = 100;

/// Local worker-share weights. A source without its own weight shares the general pool.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allocations {
    pub general: Option<u32>,
    #[serde(default)]
    pub sources: BTreeMap<Source, u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineSetting {
    pub state: MachineState,
    /// When a `checks-only` or `off` state ends: hub upkeep then returns the machine to
    /// `active`. `None` keeps the state until someone changes it. A state set by a session
    /// gets [`SESSION_STATE_HOURS`] unless the session asks to keep it indefinitely, because a
    /// mitigation outlived its reason on 2026-11-26: a justiciar set cygnus to `checks-only`
    /// to stop Windows checks holding `master`, and the ticket that was to set it back waited
    /// on a condition that never came true. Its 20 cores took no tickets for eight hours while
    /// fifteen tickets waited for build slots on the two loaded Macs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_until: Option<Timestamp>,
    /// The operator's speed for the machine, which replaces the hub's measurement
    /// (`crate::machine_speed`). `None` uses the measurement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<crate::machine_speed::Speed>,
    /// A planned shutdown (`ignite shutdown`), which drains the machine before its deadline and
    /// ends when the machine has rebooted (see [`crate::shutdown`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shutdown: Option<crate::shutdown::Shutdown>,
    #[serde(flatten)]
    pub trees: TreeSettings,
}

/// How long a `checks-only` or `off` state set by a session lasts unless it asks for longer.
pub const SESSION_STATE_HOURS: f64 = 4.0;

pub const DEFAULT_TREE_CEILING_GB: u32 = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeSettings {
    pub trees_root: Option<String>,
    pub tree_space_gb: Option<TreeSpace>,
    pub tree_ceiling_gb: u32,
}

impl Default for TreeSettings {
    fn default() -> Self {
        Self {
            trees_root: None,
            tree_space_gb: None,
            tree_ceiling_gb: DEFAULT_TREE_CEILING_GB,
        }
    }
}

impl TreeSettings {
    /// The trees root this machine uses: the fleet's setting, or `fallback` when there is none
    /// or the setting is not an absolute path on this machine's operating system. A setting made
    /// while a machine ran another system can outlive the move: cygnus kept `E:\trees` from
    /// Windows after it moved to Linux, where the path is relative, and its daemon made a folder
    /// named `E:\trees` inside the checkout.
    pub fn root(&self, fallback: &std::path::Path) -> std::path::PathBuf {
        self.root_on(fallback, Os::current())
    }

    fn root_on(&self, fallback: &std::path::Path, os: Option<Os>) -> std::path::PathBuf {
        match self.trees_root.as_deref() {
            Some(root) if absolute_trees_root(root, os) => root.into(),
            _ => fallback.to_owned(),
        }
    }

    /// The fleet's setting when [`TreeSettings::root`] ignores it, for `ignite doctor` to name.
    pub fn unusable_root(&self) -> Option<&str> {
        self.trees_root
            .as_deref()
            .filter(|root| !absolute_trees_root(root, Os::current()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TreeSpace {
    Gigabytes(u32),
    Automatic(Auto),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Auto {
    Auto,
}

impl fmt::Display for TreeSpace {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gigabytes(gb) => write!(formatter, "{gb}"),
            Self::Automatic(Auto::Auto) => formatter.write_str("auto"),
        }
    }
}

impl std::str::FromStr for TreeSpace {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        if raw == "auto" {
            return Ok(Self::Automatic(Auto::Auto));
        }
        raw.parse::<u32>()
            .ok()
            .filter(|gb| *gb > 0)
            .map(Self::Gigabytes)
            .ok_or_else(|| "expected a positive number of gigabytes or auto".to_owned())
    }
}

/// A volume observed by a daemon. An empty volume can hold trees directly or in one
/// top-level directory. Once populated, only the reported root is eligible.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeVolume {
    pub mount: String,
    pub root: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeVolumes {
    pub default_root: String,
    pub dedicated: Vec<TreeVolume>,
}

impl TreeVolumes {
    pub fn allows_auto(&self, root: Option<&str>, os: Os) -> bool {
        let normalize = |path: &str| match os {
            Os::Macos | Os::Linux => path.trim_end_matches('/').to_owned(),
            Os::Windows => path.replace('\\', "/").trim_end_matches('/').to_lowercase(),
        };
        let root = normalize(root.unwrap_or(&self.default_root));
        self.dedicated.iter().any(|volume| {
            if let Some(known) = &volume.root {
                return root == normalize(known);
            }
            let mount = normalize(&volume.mount);
            root == mount
                || root
                    .strip_prefix(&format!("{mount}/"))
                    .is_some_and(|relative| !relative.is_empty() && !relative.contains('/'))
        })
    }
}

/// Fleet edits can target a machine on a different operating system.
pub fn absolute_trees_root(path: &str, os: Option<Os>) -> bool {
    let drive_root = |path: &str| {
        let bytes = path.as_bytes();
        bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\')
    };
    let mac = path.starts_with('/');
    let windows = drive_root(path) || path.strip_prefix(r"\\?\").is_some_and(drive_root);
    !path.chars().any(char::is_control)
        && match os {
            Some(Os::Macos | Os::Linux) => mac,
            Some(Os::Windows) => windows,
            None => mac || windows,
        }
        && !path
            .split(['/', '\\'])
            .any(|part| part == "." || part == "..")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MachineState {
    #[default]
    Active,
    ChecksOnly,
    Off,
}

impl fmt::Display for MachineState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Active => "active",
            Self::ChecksOnly => "checks-only",
            Self::Off => "off",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderSetting {
    pub enabled: bool,
    /// The provider's weight in the mix of new work. Zero keeps the provider out of the mix, so
    /// a provider without a setting takes no unpinned work; with the switch on it still takes
    /// tickets pinned to it with a `provider:` label (see [`Self::takes_ticket`]).
    pub share: u32,
    /// Hold new work when a weekly window reaches this percentage.
    pub stop_percent: u32,
    /// Hold new work when the 5-hour window reaches this percentage. `None` uses
    /// `stop_percent`, which is what settings saved before the two windows had separate
    /// percentages mean. Hitting the 5-hour limit costs a few hours at most while hitting a
    /// weekly one can cost days, so this one is usually higher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub five_hour_stop_percent: Option<u32>,
    /// Keep offering work when a usage sample reaches the stop percentage.
    #[serde(default)]
    pub ignore_usage_threshold: bool,
    /// Take work only when no provider without this flag can take the ticket on the asking
    /// machine, for example because every plan provider is on a usage hold. This suits a
    /// provider billed per token, such as one that runs the CLI with an API key: it covers the
    /// gap while plans are held and stays idle while they have room. It still needs a positive
    /// share, which weighs it against other fallback providers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fallback: bool,
    /// Dollars the provider's CLI turns may cost in a UTC calendar month, or zero for no budget.
    /// The hub adds up the `cost_usd` each turn reports and shows the total as the window
    /// [`crate::plan_usage::MONTHLY_LABEL`], which holds new work at 100% of the budget even
    /// when `ignore_usage_threshold` is set. This suits a provider billed per token, such as one
    /// that runs the CLI with an API key.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub monthly_dollars: u32,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl Default for ProviderSetting {
    fn default() -> Self {
        Self {
            enabled: true,
            share: 0,
            stop_percent: DEFAULT_HOLD_PERCENT,
            five_hour_stop_percent: None,
            ignore_usage_threshold: false,
            fallback: false,
            monthly_dollars: 0,
        }
    }
}

impl ProviderSetting {
    /// Whether unpinned new work may go to this provider: it is on and has a positive share.
    pub fn takes_work(self) -> bool {
        self.enabled && self.share > 0
    }

    /// Whether a ticket may go to this provider. `pinned` says the ticket's `provider:` label
    /// names this provider. A provider that is on with a share of zero takes only such tickets,
    /// so an operator can route chosen tickets to it (a model trial's arm, say) without giving it
    /// a place in the mix. The off switch still refuses every ticket.
    pub fn takes_ticket(self, pinned: bool) -> bool {
        self.enabled && (self.share > 0 || pinned)
    }

    /// `on`, `off`, `pinned only (share 0)` when the switch is on but the share is zero, or
    /// `fallback` for an on provider with a share that takes work only when no other can.
    pub fn state(self) -> &'static str {
        match (self.enabled, self.share) {
            (false, _) => "off",
            (true, 0) => "pinned only (share 0)",
            (true, _) if self.fallback => "fallback",
            (true, _) => "on",
        }
    }

    /// The 5-hour window's stop percentage.
    pub fn five_hour_stop(self) -> u32 {
        self.five_hour_stop_percent.unwrap_or(self.stop_percent)
    }

    /// The stop percentage of the window labelled `label`.
    pub fn stop_percent_for(self, label: &str) -> u32 {
        if crate::plan_usage::is_monthly(label) {
            100
        } else if crate::plan_usage::is_five_hour(label) {
            self.five_hour_stop()
        } else {
            self.stop_percent
        }
    }

    pub fn usage_policy(self) -> String {
        let policy = if self.ignore_usage_threshold {
            "continue past usage threshold".to_owned()
        } else if self.five_hour_stop() == self.stop_percent {
            format!("stop at {}%", self.stop_percent)
        } else {
            format!(
                "stop at {}% of 5-hour, {}% of weekly",
                self.five_hour_stop(),
                self.stop_percent
            )
        };
        if self.monthly_dollars > 0 {
            format!("{policy}, ${} a month", self.monthly_dollars)
        } else {
            policy
        }
    }
}

impl FleetSettings {
    pub fn machine(&self, name: &str) -> MachineSetting {
        self.machines.get(name).cloned().unwrap_or_default()
    }

    /// The machines whose `checks-only` or `off` state has ended by `now`.
    pub fn lapsed_states(&self, now: Timestamp) -> Vec<String> {
        self.machines
            .iter()
            .filter(|(_, setting)| {
                setting.state != MachineState::Active
                    && setting.state_until.is_some_and(|until| until <= now)
            })
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Drops an end time that no longer applies: `active` has none, and a state changed
    /// without a new end time (from the dashboard, say) does not inherit the old one.
    pub fn normalize_state_ends(&mut self, before: &Self) {
        for (name, setting) in &mut self.machines {
            let previous = before.machine(name);
            if setting.state == MachineState::Active
                || (setting.state != previous.state && setting.state_until == previous.state_until)
            {
                setting.state_until = None;
            }
        }
    }

    pub fn provider(&self, name: &str) -> ProviderSetting {
        self.providers.get(name).copied().unwrap_or_default()
    }

    /// The cloud policy, or its default when none is stored.
    pub fn cloud(&self) -> CloudPolicy {
        self.cloud.unwrap_or_default()
    }

    /// Whether hub upkeep freezes ordinary landings when `master` falls behind `staging`.
    /// Defaults to true when not stored.
    pub fn freeze_landings(&self) -> bool {
        self.freeze_landings.unwrap_or(true)
    }

    /// The freeze setting as `ignite fleet` prints it. The setting only allows upkeep to freeze
    /// landings when `master` lags; it is not a freeze. Workers and vizier rounds read the old
    /// line, `landings freeze: on`, as a freeze in force and blamed idle slots and held
    /// landings on it, so the line names the setting and the command that shows a real freeze.
    pub fn freeze_line(&self) -> &'static str {
        if self.freeze_landings() {
            "automatic landings freeze: enabled (`ignite emergency` shows whether one is in force)"
        } else {
            "automatic landings freeze: disabled"
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        for (name, machine) in &self.machines {
            let trees = &machine.trees;
            if trees
                .trees_root
                .as_deref()
                .is_some_and(|root| !absolute_trees_root(root, None))
            {
                return Err(format!(
                    "machine {name}: trees root must be an absolute path"
                ));
            }
            if trees.tree_ceiling_gb == 0 || trees.tree_space_gb == Some(TreeSpace::Gigabytes(0)) {
                return Err(format!(
                    "machine {name}: tree space and ceiling must be positive"
                ));
            }
        }
        for (name, provider) in &self.providers {
            if provider.share > 1_000 {
                return Err(format!("provider {name}: share must be at most 1,000"));
            }
            if provider.monthly_dollars > 1_000_000 {
                return Err(format!(
                    "provider {name}: monthly budget must be at most $1,000,000"
                ));
            }
            if !(1..=100).contains(&provider.stop_percent)
                || !(1..=100).contains(&provider.five_hour_stop())
            {
                return Err(format!(
                    "provider {name}: stop percentage must be from 1 to 100"
                ));
            }
        }
        if self
            .allocations
            .as_ref()
            .and_then(|allocations| allocations.general)
            .is_some_and(|weight| weight > 100_000)
        {
            return Err("General pool weight must be at most 100,000".to_owned());
        }
        if let Some((source, _)) = self
            .allocations
            .iter()
            .flat_map(|allocations| &allocations.sources)
            .find(|(_, weight)| **weight > 100_000)
        {
            return Err(format!(
                "{} allocation must be at most 100,000",
                source.label()
            ));
        }
        if self.cloud().max_sessions > MAX_CLOUD_SESSIONS {
            return Err(format!(
                "cloud: at most {MAX_CLOUD_SESSIONS} sessions may be open at once"
            ));
        }
        if self.cloud().codex_sessions > MAX_CLOUD_SESSIONS {
            return Err(format!(
                "cloud: at most {MAX_CLOUD_SESSIONS} Codex sessions may be open at once"
            ));
        }
        Ok(())
    }
}

/// Adds the changes to the General pool's weight and the sources' allocations to `changes`.
fn allocation_changes(before: &FleetSettings, after: &FleetSettings, changes: &mut Vec<String>) {
    let default = Allocations::default();
    let old = before.allocations.as_ref().unwrap_or(&default);
    let new = after.allocations.as_ref().unwrap_or(&default);
    let describe =
        |weight: Option<u32>| weight.map_or_else(|| "inherited".to_owned(), |n| n.to_string());
    if old.general != new.general {
        let weight =
            |general: Option<u32>| general.unwrap_or(crate::shares::DEFAULT_GENERAL_ALLOCATION);
        changes.push(format!(
            "general pool weight {} -> {}",
            weight(old.general),
            weight(new.general)
        ));
    }
    for source in Source::ALL {
        if old.sources.get(&source) != new.sources.get(&source) {
            changes.push(format!(
                "{} allocation {}",
                source.label(),
                describe(new.sources.get(&source).copied())
            ));
        }
    }
}

/// One machine's entry in a fleet change log line.
fn machine_change(name: &str, previous: &MachineSetting, setting: &MachineSetting) -> String {
    let mut change = format!("machine {name}: {}", setting.state);
    if let Some(until) = setting.state_until {
        let _ = write!(change, " until {until}");
    }
    crate::shutdown::describe_change(previous.shutdown, setting.shutdown, &mut change);
    let trees = &setting.trees;
    if previous.trees.trees_root != trees.trees_root {
        let _ = write!(
            change,
            ", trees root {}",
            trees.trees_root.as_deref().unwrap_or("repository default")
        );
    }
    if previous.trees.tree_space_gb != trees.tree_space_gb {
        let _ = write!(
            change,
            ", tree space {}",
            trees
                .tree_space_gb
                .map_or_else(|| "unset".to_owned(), |space| space.to_string())
        );
    }
    if previous.trees.tree_ceiling_gb != trees.tree_ceiling_gb {
        let _ = write!(change, ", tree ceiling {} GB", trees.tree_ceiling_gb);
    }
    if previous.speed != setting.speed {
        match setting.speed {
            Some(speed) => {
                let _ = write!(change, ", speed {speed}");
            }
            None => change.push_str(", speed measured"),
        }
    }
    change
}

/// One line describing the entries changed in a fleet settings write.
pub fn summary(before: &FleetSettings, after: &FleetSettings) -> String {
    let mut changes = Vec::new();
    for name in before
        .machines
        .keys()
        .chain(after.machines.keys())
        .collect::<BTreeSet<_>>()
    {
        match after.machines.get(name) {
            Some(setting) if before.machines.get(name) != Some(setting) => {
                changes.push(machine_change(name, &before.machine(name), setting));
            }
            None => changes.push(format!("machine {name}: defaults restored")),
            Some(_) => {}
        }
    }
    for name in before
        .providers
        .keys()
        .chain(after.providers.keys())
        .collect::<BTreeSet<_>>()
    {
        match after.providers.get(name) {
            Some(setting) if before.providers.get(name) != Some(setting) => {
                changes.push(format!(
                    "provider {name}: {}, share {}, {}",
                    setting.state(),
                    setting.share,
                    setting.usage_policy()
                ));
            }
            None => changes.push(format!("provider {name}: defaults restored")),
            Some(_) => {}
        }
    }
    allocation_changes(before, after, &mut changes);
    if before.cloud() != after.cloud() {
        let cloud = after.cloud();
        let state = if cloud.enabled { "on" } else { "off" };
        // `enabled` governs Claude sessions only, so the summary says that Codex sessions go on
        // starting when the cloud is switched off: on 2026-12-08 "cloud: off" left four Codex
        // sessions starting through a fleet-wide pause.
        let codex = if cloud.codex_sessions > 0 || before.cloud().codex_sessions > 0 {
            format!(
                ", Codex keeps {} open whether the cloud is on or off",
                cloud.codex_sessions
            )
        } else {
            String::new()
        };
        changes.push(format!(
            "cloud: {state}, at most {} sessions{codex}",
            cloud.max_sessions
        ));
    }
    if before.freeze_landings() != after.freeze_landings() {
        let state = if after.freeze_landings() {
            "enabled"
        } else {
            "disabled"
        };
        changes.push(format!("automatic landings freeze: {state}"));
    }
    if changes.is_empty() {
        "No fleet settings changed".to_owned()
    } else {
        changes.join(" | ")
    }
}

/// The fleet policy a daemon needs after a heartbeat or a restart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FleetNotice {
    pub version: u64,
    pub state: MachineState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_actor: Option<String>,
    #[serde(default, flatten)]
    pub trees: TreeSettings,
    /// The machine's planned shutdown, whose deadline its daemon wraps up and stops work for.
    /// A hub that predates it sends none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shutdown: Option<crate::shutdown::Shutdown>,
    /// Platforms on which every machine is off or has sent no heartbeat for half an hour, so
    /// tip verification defers their checks.
    pub off_platforms: BTreeSet<Os>,
    /// Platforms with a live checks-only machine and no live active machine.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub checks_only_platforms: BTreeSet<Os>,
    /// Platforms with an open platform-wait ticket after tip verification waited an hour on them,
    /// so promotion defers them until they recover.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub waited_platforms: BTreeSet<Os>,
    pub holds: BTreeMap<String, Vec<Hold>>,
    /// The fleet's provider settings, so the daemon probes first the CLI apps that may take
    /// work. A provider missing here has the default setting. A hub that predates it sends none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub providers: BTreeMap<String, ProviderSetting>,
}

/// A proposed write and the version the operator edited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetUpdate {
    pub version: u64,
    pub settings: FleetSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FleetView {
    pub settings: FleetSettings,
    pub changes: Vec<FleetChange>,
    pub machines: Vec<FleetMachine>,
    pub usage: Vec<ProviderSample>,
    pub holds: BTreeMap<String, Vec<Hold>>,
    /// The cloud's sessions and dispatch answers, when `[pool.cloud]` is configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<crate::protocol::cloud::CloudStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetChange {
    pub seq: i64,
    pub at: Timestamp,
    pub actor: String,
    pub summary: String,
    pub settings: FleetSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FleetMachine {
    pub id: MachineId,
    pub name: String,
    pub os: Os,
    pub last_seen: Timestamp,
    pub capacity: Option<CapacityReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<crate::protocol::machine_state::MachineSnapshot>,
    /// The speed dispatch uses: the operator's setting, else the hub's measurement, else none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<crate::machine_speed::Speed>,
}

/// One usage window, or a sample with no windows if the CLI had no usage figures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderSample {
    pub provider: String,
    pub at: Timestamp,
    pub machine: MachineId,
    pub status: String,
    pub label: Option<String>,
    pub percent_used: Option<f64>,
    pub resets_at: Option<String>,
    pub note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trees_root_from_another_system_falls_back_to_the_default() {
        let fallback = std::path::Path::new("/repo/.worktrees");
        let windows = TreeSettings {
            trees_root: Some(r"E:\trees".to_owned()),
            ..TreeSettings::default()
        };
        assert_eq!(windows.root_on(fallback, Some(Os::Linux)), fallback);
        assert_eq!(
            windows.root_on(fallback, Some(Os::Windows)),
            std::path::PathBuf::from(r"E:\trees")
        );
        let unix = TreeSettings {
            trees_root: Some("/srv/trees".to_owned()),
            ..TreeSettings::default()
        };
        assert_eq!(
            unix.root_on(fallback, Some(Os::Linux)),
            std::path::PathBuf::from("/srv/trees")
        );
        assert_eq!(unix.root_on(fallback, Some(Os::Windows)), fallback);
        assert_eq!(
            TreeSettings::default().root_on(fallback, Some(Os::Linux)),
            fallback
        );
    }

    #[test]
    fn missing_entries_use_fleet_defaults() {
        let settings = FleetSettings::default();
        assert_eq!(settings.version, 0);
        assert_eq!(settings.machine("host").state, MachineState::Active);
        assert!(settings.provider("agent").enabled);
        assert_eq!(settings.provider("agent").share, 0);
        assert_eq!(settings.provider("agent").stop_percent, 99);
    }

    #[test]
    fn provider_limits_include_their_boundaries() {
        for (share, stop_percent, five_hour_stop_percent, valid) in [
            (0, 1, None, true),
            (1_000, 100, Some(1), true),
            (0, 99, Some(100), true),
            (1_001, 99, None, false),
            (0, 0, None, false),
            (0, 101, None, false),
            (0, 99, Some(0), false),
            (0, 99, Some(101), false),
        ] {
            let settings = FleetSettings {
                providers: BTreeMap::from([(
                    "agent".to_owned(),
                    ProviderSetting {
                        enabled: false,
                        share,
                        stop_percent,
                        five_hour_stop_percent,
                        ..ProviderSetting::default()
                    },
                )]),
                ..FleetSettings::default()
            };
            assert_eq!(settings.validate().is_ok(), valid, "{settings:?}");
        }
    }

    #[test]
    fn the_cloud_policy_defaults_to_off_with_one_session_and_older_rows_decode() {
        // A row stored before the cloud policy existed.
        let old: FleetSettings =
            serde_json::from_str(r#"{"version":7,"machines":{},"providers":{}}"#).unwrap();
        assert_eq!(old.cloud, None);
        assert_eq!(
            old.cloud(),
            CloudPolicy {
                enabled: false,
                max_sessions: 1,
                codex_sessions: 0,
            }
        );
        let partial: FleetSettings = serde_json::from_str(
            r#"{"version":7,"machines":{},"providers":{},"cloud":{"enabled":true,"max_sessions":2}}"#,
        )
        .unwrap();
        assert_eq!(partial.cloud().max_sessions, 2);
        assert_eq!(partial.cloud().codex_sessions, 0);
        assert!(partial.cloud().enabled);
        let mut on = old.clone();
        on.cloud = Some(CloudPolicy {
            enabled: true,
            max_sessions: 0,
            codex_sessions: 0,
        });
        let json = serde_json::to_string(&on).unwrap();
        assert_eq!(serde_json::from_str::<FleetSettings>(&json).unwrap(), on);
        assert!(on.validate().is_ok());
        assert_eq!(summary(&old, &on), "cloud: on, at most 0 sessions");
        on.cloud = Some(CloudPolicy {
            enabled: false,
            max_sessions: 1,
            codex_sessions: 2,
        });
        let json = serde_json::to_string(&on).unwrap();
        assert_eq!(serde_json::from_str::<FleetSettings>(&json).unwrap(), on);
        assert!(on.validate().is_ok());
        assert_eq!(
            summary(&old, &on),
            "cloud: off, at most 1 sessions, Codex keeps 2 open whether the cloud is on or off"
        );
        on.cloud = Some(CloudPolicy {
            enabled: true,
            max_sessions: MAX_CLOUD_SESSIONS + 1,
            codex_sessions: 0,
        });
        assert!(on.validate().is_err());
        on.cloud = Some(CloudPolicy {
            enabled: false,
            max_sessions: 1,
            codex_sessions: MAX_CLOUD_SESSIONS + 1,
        });
        assert!(on.validate().is_err());
    }

    #[test]
    fn change_summary_names_edits_and_removed_entries() {
        let before = FleetSettings {
            machines: BTreeMap::from([("host".to_owned(), MachineSetting::default())]),
            providers: BTreeMap::from([("agent".to_owned(), ProviderSetting::default())]),
            ..FleetSettings::default()
        };
        let mut after = before.clone();
        after.version += 1;
        after.machines.clear();
        after.providers.get_mut("agent").unwrap().share = 50;
        assert_eq!(
            summary(&before, &after),
            "machine host: defaults restored | provider agent: on, share 50, stop at 99%"
        );
        after
            .providers
            .get_mut("agent")
            .unwrap()
            .five_hour_stop_percent = Some(85);
        assert!(
            summary(&before, &after)
                .ends_with("provider agent: on, share 50, stop at 85% of 5-hour, 99% of weekly")
        );
    }

    /// The freeze setting reads as a setting, never as a freeze in force: the old line,
    /// `landings freeze: on`, was read as one while no emergency existed.
    #[test]
    fn the_freeze_setting_is_not_shown_as_a_freeze_in_force() {
        let enabled = FleetSettings::default();
        assert!(
            enabled
                .freeze_line()
                .contains("enabled (`ignite emergency` shows")
        );
        let disabled = FleetSettings {
            freeze_landings: Some(false),
            ..FleetSettings::default()
        };
        assert_eq!(
            disabled.freeze_line(),
            "automatic landings freeze: disabled"
        );
        assert_eq!(
            summary(&enabled, &disabled),
            "automatic landings freeze: disabled"
        );
    }
}
