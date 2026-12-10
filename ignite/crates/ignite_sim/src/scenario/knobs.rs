//! The knob types that take either a number or a word, and the enums of word-valued knobs.

use std::fmt;

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

/// A number, or a word that switches the rule off.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Limit {
    Value(f64),
    Off(Never),
}

impl Limit {
    /// The number, or `None` when switched off.
    pub fn value(self) -> Option<f64> {
        match self {
            Limit::Value(v) => Some(v),
            Limit::Off(_) => None,
        }
    }
}

/// The words that switch a [`Limit`] off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Never {
    Off,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Supply {
    /// Tickets arrive when they did in history.
    Historical,
    /// The pool always has ready work, up to `ready_floor`.
    Saturated,
}

/// The fewest ready tickets a saturated run keeps: a multiple of the worker slots
/// (`"2x-slots"`), or a count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReadyFloor {
    SlotsTimes(f64),
    Count(u32),
}

impl Serialize for ReadyFloor {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            ReadyFloor::SlotsTimes(n) => s.serialize_str(&format!("{n}x-slots")),
            ReadyFloor::Count(n) => s.serialize_u32(*n),
        }
    }
}

impl<'de> Deserialize<'de> for ReadyFloor {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = ReadyFloor;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a count or \"<n>x-slots\"")
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<ReadyFloor, E> {
                u32::try_from(v)
                    .map(ReadyFloor::Count)
                    .map_err(|_| E::custom("ready_floor must be non-negative"))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<ReadyFloor, E> {
                self.visit_i64(v as i64)
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<ReadyFloor, E> {
                v.strip_suffix("x-slots")
                    .and_then(|n| n.parse::<f64>().ok())
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .map(ReadyFloor::SlotsTimes)
                    .ok_or_else(|| E::custom(format!("invalid ready_floor {v:?}")))
            }
        }
        d.deserialize_any(V)
    }
}

/// Per-machine overrides of `[fleet]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workers: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cores: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<MachineState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MachineState {
    Active,
    ChecksOnly,
    Off,
}

/// Cloud sessions: as in the snapshot, none, or a number at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Cloud {
    Sessions(u32),
    Mode(CloudMode),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudMode {
    Snapshot,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LandMode {
    Verdict,
    Strict,
}

/// How a gate reports failures: at the first, after all, or as they come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Report {
    First,
    All,
    Stream,
}

/// Cores of a tip round's builds: a number, or derived from the machine as the daemon does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TipCores {
    Cores(u32),
    Derived(Derived),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Derived {
    Derived,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PostMaster {
    Run,
    Skip,
}

/// Where a family's checks run.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StageRule {
    At(StagePlace),
    Every { every_hours: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StagePlace {
    /// Chosen by score at the gate and in tip rounds, as today.
    Score,
    /// Always at the gate.
    Gate,
    /// Always in tip rounds before `master` moves.
    Tip,
    /// After `master` moves.
    Post,
    Off,
}

/// A faster replacement for a family's checks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replace {
    /// The new checks' cost as a share of the old.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    /// The new build's cost as a share of the old.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_cost: Option<f64>,
    /// The share of the old checks' detections the new ones make.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detect: Option<f64>,
    /// Hours of work to write the replacement, paid by a ticket at the start of the run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engineering_hours: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RevertOn {
    Never,
    Product,
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnFreeze {
    Hold,
    Release,
}

/// Exploration's finds per CPU hour: a number, or as the snapshot measured.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum YieldRate {
    Value(f64),
    Snapshot(FromSnapshot),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FromSnapshot {
    Snapshot,
}
