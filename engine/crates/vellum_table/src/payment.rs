//! Payment facts stored with an assisted cast and reused during replay.

use serde::{Deserialize, Serialize};

use crate::state::{ObjectId, Player};

/// The manual pool's counter names in mana color order.
pub const POOL: [&str; 6] = ["W", "U", "B", "R", "G", "C"];

/// The table's mana pool, in the order of `POOL`.
#[must_use]
pub fn pool(player: &Player) -> [u32; 6] {
    POOL.map(|name| {
        player
            .counters
            .iter()
            .find(|(counter, _)| counter == name)
            .and_then(|(_, amount)| u32::try_from(*amount).ok())
            .unwrap_or_default()
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedPayment {
    pub taps: Vec<SourceTap>,
    pub floating_spent: [u32; 6],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceTap {
    pub source: ObjectId,
    /// Index in `POOL`.
    pub color: u8,
    pub produced: u8,
    pub spent: u8,
}
