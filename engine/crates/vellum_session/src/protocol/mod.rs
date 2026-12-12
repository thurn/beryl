//! Building the `PlayerView` protocol ([`vellum_protocol::protocol`]) from one player's
//! [`Observation`](vellum_engine::Observation), so a view carries nothing that player does not
//! know.

mod build;
mod candidates;
mod costs;
mod decide;
mod defined_pt;
mod event;
mod hand_keyword;
mod handling;
mod outcome;
mod progress;
pub(crate) mod rules_text;
mod stack;

pub use build::*;
pub(crate) use candidates::*;
pub(crate) use decide::*;
pub use event::*;
pub(crate) use hand_keyword::HandKeyword;
pub(crate) use handling::shown;
use outcome::outcome_view;
pub(crate) use outcome::{last_loser, loss_reason};
use stack::{stack_item, stack_item_cast};
pub use vellum_protocol::protocol::*;

#[cfg(test)]
mod tests;
