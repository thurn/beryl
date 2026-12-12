//! The snapshot: the SQLite file a run reads instead of the hub database. Its
//! tables are in [`schema::SCHEMA`], one typed row struct per table below, and [`Snapshot::open`]
//! and [`Snapshot::write`] move whole snapshots between the two.
//!
//! Times are UTC RFC 3339 text in the file ([`Timestamp`]). Lists and maps are JSON text, and
//! flags are 0 or 1. No ticket title, body, comment text or command output is held.

pub mod buckets;
mod read;
pub mod schema;
mod write;

use std::collections::BTreeMap;
use std::fmt;

use ignite_core::time::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub use schema::SCHEMA_VERSION;

/// Why a snapshot could not be read or written.
#[derive(Debug)]
pub struct SnapshotError(pub String);

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SnapshotError {}

impl From<rusqlite::Error> for SnapshotError {
    fn from(e: rusqlite::Error) -> Self {
        SnapshotError(e.to_string())
    }
}

/// A row of one table. Field names are column names.
pub trait Row: Serialize + DeserializeOwned {
    const TABLE: &'static str;
}

/// A whole snapshot in memory. Each list is in the order its rows were written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub meta: Meta,
    pub machines: Vec<Machine>,
    pub machine_states: Vec<MachineSpan>,
    pub outside_load: Vec<OutsideLoad>,
    pub tickets: Vec<Ticket>,
    pub allocations: Vec<Allocation>,
    pub edges: Vec<Edge>,
    pub claims: Vec<Claim>,
    pub commands: Vec<Command>,
    pub failures: Vec<Failure>,
    pub builds: Vec<Build>,
    pub tips: Vec<Tip>,
    pub tip_rounds: Vec<TipRound>,
    pub tip_round_spans: Vec<TipRoundSpan>,
    pub tip_costs: Vec<TipCost>,
    pub regressions: Vec<Regression>,
    pub fix_outcomes: Vec<FixOutcome>,
    pub reverts: Vec<Revert>,
    pub emergencies: Vec<Emergency>,
    pub checks: Vec<Check>,
    pub check_areas: Vec<CheckArea>,
    pub check_days: Vec<CheckDay>,
    pub check_states: Vec<CheckState>,
    pub flakes: Vec<Flake>,
    pub explore: Vec<Explore>,
    pub manifests: Vec<Manifest>,
}

macro_rules! rows {
    ($($table:literal => $(#[$doc:meta])* $name:ident { $($body:tt)* })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        pub struct $name { $($body)* }
        impl Row for $name {
            const TABLE: &'static str = $table;
        }
    )*};
}

rows! {
    "meta" =>
    /// The snapshot's one row of facts about itself.
    Meta {
        pub schema_version: i64,
        pub window_from: Timestamp,
        pub window_to: Timestamp,
        /// Where the warm-up days begin, before `window_from`.
        pub warmup_from: Timestamp,
        /// The Ignite commit in force at `window_to`.
        pub ignite_commit: String,
        /// The repository's `staging` commit at `window_to`.
        pub repository_commit: String,
        pub extracted: Timestamp,
    }
    "machines" =>
    Machine {
        pub name: String,
        pub os: String,
        pub physical_cores: u32,
        pub logical_cores: u32,
        pub memory_mb: u64,
        /// Relative speed, from `ignite_core::machine_speed` over the window's records.
        pub speed: f64,
        pub tip_build_cores: u32,
        pub worker_slots: u32,
        pub tree_slots: u32,
        /// `fleet` or `cloud`.
        pub kind: String,
        /// For a cloud container, its first and last record.
        pub first: Option<Timestamp>,
        pub last: Option<Timestamp>,
    }
    "machine_states" =>
    /// A span in which a machine was `active`, `checks-only` or `off`.
    MachineSpan {
        pub machine: String,
        pub state: String,
        pub began: Timestamp,
        pub ended: Option<Timestamp>,
    }
    "outside_load" =>
    OutsideLoad {
        pub machine: String,
        pub at: Timestamp,
        /// Cores busy with work outside Ignite.
        pub outside_cores: f64,
        pub cpu_percent: f64,
        pub idle_workers: u32,
        pub working_workers: u32,
        pub ready_tickets: u32,
    }
    "tickets" =>
    Ticket {
        pub id: String,
        pub parent: Option<String>,
        /// The root epic.
        pub epic: Option<String>,
        #[serde(with = "json")]
        pub labels: Vec<String>,
        pub priority: i64,
        pub kind: String,
        pub created: Timestamp,
        pub closed: Option<Timestamp>,
        pub estimate_minutes: Option<f64>,
        /// Product work, by the scenario's `[classify]` rules at extraction.
        #[serde(with = "flag")]
        pub product: bool,
        #[serde(with = "json")]
        pub commits: Vec<String>,
        #[serde(with = "json")]
        pub files: Vec<String>,
        #[serde(with = "json")]
        pub areas: Vec<String>,
    }
    "allocations" =>
    /// An epic's worker allocation from `at` on.
    Allocation {
        pub epic: String,
        pub at: Timestamp,
        pub allocation: f64,
    }
    "edges" =>
    /// `ticket` waits for `depends_on`.
    Edge {
        pub ticket: String,
        pub depends_on: String,
    }
    "claims" =>
    Claim {
        pub ticket: String,
        pub session: String,
        pub machine: String,
        pub provider: String,
        pub claimed: Timestamp,
        pub ended: Option<Timestamp>,
        /// `landed`, `released`, `closed` or `stopped`, or `open` for a claim still held at the
        /// window's end, which has no `ended`.
        pub how: String,
    }
    "commands" =>
    Command {
        pub id: i64,
        pub machine: String,
        pub ticket: Option<String>,
        pub session: Option<String>,
        pub tree: Option<String>,
        pub verb: String,
        pub class: String,
        pub family: Option<String>,
        /// When it started: the record's time less its wall time.
        pub started: Timestamp,
        pub queued_s: f64,
        pub wall_s: f64,
        pub cpu_s: f64,
        pub instructions: Option<f64>,
        pub peak_mb: i64,
        pub outcome: Option<String>,
        pub commit_sha: Option<String>,
    }
    "failures" =>
    Failure {
        pub command: i64,
        pub check_name: String,
        pub family: String,
        pub platform: Option<String>,
        /// The immediate rerun passed.
        #[serde(with = "flag")]
        pub flaky: bool,
    }
    "builds" =>
    Build {
        pub command: i64,
        pub units: u32,
        pub rebuilt: u32,
        pub rebuilt_cpu_s: f64,
        pub total_cpu_s: f64,
    }
    "tips" =>
    Tip {
        pub commit_sha: String,
        pub seen: Timestamp,
        pub verified: Option<Timestamp>,
        pub state: String,
    }
    "tip_rounds" =>
    TipRound {
        pub id: i64,
        pub commit_sha: String,
        pub machine: String,
        pub at: Timestamp,
        pub wall_s: f64,
        pub ran: i64,
        pub cached: i64,
        pub checks_s: f64,
        pub listing_s: f64,
        pub building_s: f64,
        pub waiting_s: f64,
    }
    "tip_round_spans" =>
    TipRoundSpan {
        pub round: i64,
        pub family: String,
        pub phase: String,
        pub start_s: f64,
        pub end_s: f64,
    }
    "tip_costs" =>
    TipCost {
        pub commit_sha: String,
        pub family: String,
        pub claim_seconds: f64,
        /// CPU seconds by check name.
        #[serde(with = "json")]
        pub costs: BTreeMap<String, f64>,
        pub at: Timestamp,
    }
    "regressions" =>
    Regression {
        pub check_name: String,
        pub ticket: String,
        pub first_bad: String,
        pub last_good: String,
        pub state: String,
        pub platform: Option<String>,
        pub culprit_ticket: Option<String>,
        /// When the regression ticket was created and closed.
        pub created: Option<Timestamp>,
        pub closed: Option<Timestamp>,
    }
    "fix_outcomes" =>
    FixOutcome {
        pub check_name: String,
        pub ticket: String,
        pub at: Timestamp,
        /// `product`, `test-only` or `none`.
        pub outcome: String,
        /// `regression` or `flaky`.
        pub source: String,
        pub first_bad: Option<String>,
        pub fixing_commit: Option<String>,
    }
    "reverts" =>
    Revert {
        pub culprit: String,
        pub revert: String,
        pub check_name: Option<String>,
        /// The hub records no reason for a revert, so this is what became of the reverted
        /// ticket: `landed`, `closed`, `superseded` or `open`.
        pub reason: String,
        pub at: Timestamp,
    }
    "emergencies" =>
    Emergency {
        pub seq: i64,
        pub at: Timestamp,
        /// `declare`, `renew`, `allow`, `adopt`, `end` or `impose`.
        pub kind: String,
        pub ticket: Option<String>,
        pub session: Option<String>,
    }
    "checks" =>
    Check {
        pub name: String,
        pub family: String,
        /// `regression` or `exploration`.
        pub kind: String,
        pub platform: Option<String>,
        /// `on`, `off` or `uncached` at the start of the warm-up.
        pub state: String,
        pub median_cost: Option<f64>,
        /// `instructions` (billions) or `cpu_s`.
        pub unit: String,
        #[serde(with = "flag")]
        pub protected: bool,
    }
    "check_areas" =>
    /// Runs and failures after changes to an area: one check's, or, with no `check_name`, the
    /// sums over the `checks` checks of `family` that never failed.
    CheckArea {
        pub check_name: Option<String>,
        pub family: String,
        pub area: String,
        pub runs: u32,
        pub failures: u32,
        pub checks: u32,
    }
    "check_days" =>
    CheckDay {
        pub day: String,
        pub check_name: String,
        pub stage: String,
        pub runs: u32,
        pub failures: u32,
        pub cpu_s: f64,
    }
    "check_states" =>
    CheckState {
        pub check_name: String,
        pub state: String,
        pub previous: String,
        pub at: Timestamp,
    }
    "flakes" =>
    Flake {
        pub check_name: String,
        pub commit_sha: String,
        pub machine: String,
        pub at: Timestamp,
    }
    "explore" =>
    Explore {
        pub family: String,
        pub day: String,
        pub bugs: u32,
        pub instructions: f64,
    }
    "manifests" =>
    /// A configuration file's text at `warmup` or at `to`.
    Manifest {
        pub moment: String,
        pub commit_sha: String,
        pub path: String,
        pub text: String,
    }
}

impl Default for Meta {
    fn default() -> Self {
        Meta {
            schema_version: SCHEMA_VERSION,
            window_from: Timestamp::EPOCH,
            window_to: Timestamp::EPOCH,
            warmup_from: Timestamp::EPOCH,
            ignite_commit: String::new(),
            repository_commit: String::new(),
            extracted: Timestamp::EPOCH,
        }
    }
}

/// A value held as JSON text in its column.
mod json {
    use serde::de::{DeserializeOwned, Error as _};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(value: &T, s: S) -> Result<S::Ok, S::Error> {
        let text = serde_json::to_string(value).map_err(serde::ser::Error::custom)?;
        s.serialize_str(&text)
    }

    pub fn deserialize<'de, T: DeserializeOwned, D: Deserializer<'de>>(
        d: D,
    ) -> Result<T, D::Error> {
        let text = String::deserialize(d)?;
        serde_json::from_str(&text).map_err(D::Error::custom)
    }
}

/// A flag held as 0 or 1.
mod flag {
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serializer};

    #[allow(clippy::trivially_copy_pass_by_ref)] // serde's `with` passes a reference
    pub fn serialize<S: Serializer>(value: &bool, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_i64(i64::from(*value))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
        match i64::deserialize(d)? {
            0 => Ok(false),
            1 => Ok(true),
            n => Err(D::Error::custom(format!("flag must be 0 or 1, got {n}"))),
        }
    }
}
