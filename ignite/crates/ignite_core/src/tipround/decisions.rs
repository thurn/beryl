//! Exact check decisions for diagnosing a landing failure.

use serde::{Deserialize, Serialize};

use crate::protocol::hub::ResultKey;

/// The most exact decisions carried in one round record.
pub const ROUND_DECISION_LIMIT: usize = 128;

/// The initial decision for a listed check at this round's commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckDecision {
    pub key: ResultKey,
    pub decision: Decision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    ReusedPass,
    OutsideRunnableSet,
    AfterPromotion,
}
