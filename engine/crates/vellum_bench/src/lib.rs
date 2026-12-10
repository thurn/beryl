//! Benchmark support. `docs/benchmarking.md` explains the strategy; the `example_*`
//! benchmarks show it end to end.
//!
//! - [`rng`]: a fixed, seeded generator, so every run measures the same inputs.
//! - [`cores`]: asks the OS to run the benchmark thread on the fastest cores.
//! - [`abba`]: old-versus-new timing interleaved in one executable.
//! - [`callgrind`]: client requests to collect and dump instruction counts.
//! - [`example`]: the sample subject the `example_*` benchmarks measure.
//! - [`lucca`]: the champion benchmark, `lucca_*`: the champion's decisions at positions of
//!   every pairing of the Legacy decks and of Dandân, the corpus they come from, and the
//!   subjects the benchmarks measure.

pub mod abba;
pub mod callgrind;
pub mod cores;
pub mod example;
pub mod lucca;
pub mod rng;
