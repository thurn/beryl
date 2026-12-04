//! Building the `PlayerView` protocol ([`beryl_protocol::protocol`]) from one player's
//! [`Observation`](beryl_engine::Observation), so a view carries nothing that player does not
//! know.

mod build;
mod candidates;
mod costs;
mod decide;
mod defined_pt;
mod event;
mod handling;
mod outcome;
mod progress;
pub(crate) mod rules_text;
mod stack;

pub use beryl_protocol::protocol::*;
pub use build::*;
pub(crate) use candidates::*;
pub(crate) use decide::*;
pub use event::*;
pub(crate) use handling::shown;
use outcome::outcome_view;
use stack::{stack_item, stack_item_cast};

#[cfg(test)]
mod tests;
