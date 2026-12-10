//! Benchmark support. `docs/benchmarking.md` explains the strategy; the `example_*`
//! benchmarks show it end to end.
//!
//! - [`rng`]: a fixed, seeded generator, so every run measures the same inputs.
//! - [`cores`]: asks the OS to run the benchmark thread on the fastest cores.
//! - [`abba`]: old-versus-new timing interleaved in one executable.
//! - [`callgrind`]: client requests to collect and dump instruction counts.
//! - [`example`]: the sample subject the `example_*` benchmarks measure.
//! - [`rollout`]: the rollout benchmark, the `rollout_*` benchmarks' corpus and
//!   subjects.
//! - [`dandan`]: the same benchmark over the Dandân deck in the shared-deck format, tracked
//!   and not gated, the `dandan_*` benchmarks' corpus.
//! - [`subgame`]: a rollout step inside a subgame against one in a plain game, in `Large`.
//! - [`family`]: the present-cost benchmark, `family_*`: each family's corpus and its
//!   rollouts, every step paired with the same step on a control state.
//! - [`lucca`]: the champion benchmark, `lucca_*`: the champion's decisions at positions of
//!   every pairing of the Legacy decks and of Dandân, the corpus they come from, and the
//!   subjects the benchmarks measure.

pub mod abba;
pub mod callgrind;
pub mod cores;
pub mod dandan;
pub mod example;
pub mod family;
pub mod lucca;
pub mod rng;
pub mod rollout;
pub mod subgame;
