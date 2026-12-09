//! Turn and designation changes compiled from scripts.

use vellum_protocol::protocol::{PlayerDesignation, Side};
use vellum_protocol::script::Turn;

/// A step of the turn that a script's `set` step begins at `at`, on the script's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnChange {
    pub turn: Turn,
    pub at: u64,
    /// The number of the step that wrote it.
    pub step: usize,
}

/// The designations `player` holds from `at` on, on the script's clock, as a script's `set` step
/// says (`Fact::Designations`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesignationChange {
    pub player: Side,
    pub designations: Vec<PlayerDesignation>,
    pub at: u64,
    /// The number of the step that wrote it.
    pub step: usize,
}
