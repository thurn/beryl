//! The code behind `vellum_cli`'s commands, as a library so other tools can record the same
//! fixtures and spec moments: [`fixture::record`], [`fixture::definitions`] and
//! [`specs::trace`].
//!
//! The library names no card crate: the binary that links the cards (`crates/vellum_cli_main`, or
//! the client's recorder) passes them to every command as a [`Catalog`].

pub mod agreement;
pub mod anchor_replay;
pub mod blunders;
pub mod boards;
pub mod campaign;
pub mod catalog;
pub mod evalfit;
pub mod fit;
pub mod fixture;
pub mod freeze;
pub mod game;
pub mod gate;
pub mod hunt;
pub mod ladder;
pub mod match_log;
mod panics;
pub mod positions;
pub mod progress;
pub mod review;
pub mod screen;
pub mod script_check;
pub mod specs;
pub mod tournament;
pub mod transcript;
pub mod value;
mod walk;
pub mod why;
pub mod workers;

pub use catalog::Catalog;

/// The English words the reports print a message in, shared by every report.
pub(crate) static WORDS: std::sync::LazyLock<vellum_words::Words> =
    std::sync::LazyLock::new(vellum_words::Words::english);

/// Parses the value of `flag` as a number.
pub fn number<T: std::str::FromStr>(flag: &str, v: &str) -> Result<T, String> {
    v.parse()
        .map_err(|_| format!("{flag}: not a number: {v:?}"))
}
