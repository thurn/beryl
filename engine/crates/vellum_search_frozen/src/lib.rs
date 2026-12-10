//! `expert-frozen`: the expert as it was retuned for the cb8d5d5f mirror, a
//! fixed reference opponent for every general agent. Improving the
//! live expert or the greedy policy must not move the bar, so this is a copy of all the
//! expert plays with: its rules ([`expert`]), its combat planner, the rollout policy it falls
//! back to ([`rollout`]) and that policy's card values ([`values`]).
//!
//! Never tune it. Edit it only to follow a change of the engine's API, and only so that it
//! still plays the same: the search crate’s frozen tests pin its moves on seeded games.
//!
//! It is a yardstick for games of two players only. Its code assumes one opponent (it asks
//! for "the other player"), which the live search crate no longer does, and it is not to be
//! played in a game of more seats.

// A frozen copy reads printed faces as the live code did when it was copied, so that it plays
// the same; engine/clippy.toml's lint is for new readers.
#![allow(
    clippy::disallowed_methods,
    reason = "a frozen copy of the expert keeps the face reads it was copied with"
)]

mod expert;
mod rollout;
mod values;

pub use expert::ExpertAgent as FrozenExpertAgent;
