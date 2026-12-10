//! The fleet simulator: replays a window of Ignite's recorded history under a scenario (a set of
//! policy settings) and reports what would have changed. Each module below is one part of the
//! model, and its `//!` header lists the assumptions it makes.
//!
//! Parts talk to each other only through [`state::State`], the [`events::Effects`] they return
//! and the log ([`events::LogRow`]). [`sim::run`] is the main loop.

pub mod agents;
pub mod builds;
pub mod defects;
pub mod events;
pub mod extract;
pub mod fixture;
pub mod gate;
pub mod metrics;
pub mod rng;
pub mod scenario;
pub mod sim;
pub mod snapshot;
pub mod state;
pub mod time;
pub mod tip;
pub mod upkeep;
pub mod world;
