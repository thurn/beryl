//! The client's inspector: reads a scene and reports it as text, with no GPU.
//!
//! It also holds every recording the tests and tools read ([`recordings`]), packed into one
//! file per state of the sources they are recorded from ([`pack`]), and plays them through the
//! test driver by name ([`pages`]), or from a fixture file such as a bug report's
//! ([`fixture_file`]). [`cli`] is the text commands of `just client`.

pub mod cli;
pub mod corpus;
pub mod data;
pub mod faults;
pub mod fixture_file;
pub mod font_scale;
pub mod gate;
pub mod locale;
pub mod pack;
pub mod pages;
pub mod recordings;
pub mod relabel;
pub mod runner;
pub mod scene;
pub mod screens;
mod stories;
pub use stories::gallery_sources;
pub mod stress;

#[doc(hidden)]
pub mod internal_tests {
    pub use crate::cli::moment_tests;
    pub use crate::cli::timeline_tests;
    pub use crate::corpus::internal_tests as corpus_tests;
    pub use crate::pack::sources::internal_tests as sources_tests;
    pub use crate::recordings::internal_tests as recordings_tests;
    pub use crate::runner::internal_tests as runner_tests;
}
