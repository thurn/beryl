//! How a checkpoint writes the kinds and counts of counters on the table.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use vellum_engine::state::CounterKind;

/// A kind of counter as a save writes it: by its name in the rules
/// ([CR 122.1](https://yawgatog.com/resources/magic-rules/#R1221): "Counters with the same
/// name or description are interchangeable."), which the list of kinds gives each
/// ([`CounterKind::name`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CounterName(pub CounterKind);

impl Serialize for CounterName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0.name())
    }
}

impl<'de> Deserialize<'de> for CounterName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        CounterKind::named(&name)
            .map(CounterName)
            .ok_or_else(|| D::Error::custom(format!("no kind of counter is named {name:?}")))
    }
}

/// One kind of counter on a player. A Large game can hold the full u32 count.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerCounter {
    pub kind: CounterName,
    pub count: u32,
}
