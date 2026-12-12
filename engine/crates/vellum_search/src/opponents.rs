//! The adaptive opponent's names and constructors ([`crate::ADAPTIVE`]).

use vellum_engine::{GameTable, Small};

use crate::{
    ADAPTIVE, APP_OPPONENT, Budget, DEEP_WORK, GameAgent, LongSearch, Settings, Widening,
    decision_threads, parse_work, stop, work_name,
};

/// The name of the adaptive opponent with `work` as the effort slider's work: [`ADAPTIVE`] at
/// [`DEEP_WORK`], and otherwise `adaptive-v1@20M`, which [`agent_at_work`] builds.
#[must_use]
pub fn adaptive_at(work: u64) -> String {
    if work == DEEP_WORK {
        ADAPTIVE.to_owned()
    } else {
        format!("{ADAPTIVE}@{}", work_name(work))
    }
}

/// The slider's work in an adaptive opponent's name, [`ADAPTIVE`] or `adaptive-v1@<work>`;
/// none for any other name.
#[must_use]
pub fn adaptive_work(name: &str) -> Option<u64> {
    if name == ADAPTIVE {
        return Some(DEEP_WORK);
    }
    let work = name.strip_prefix(ADAPTIVE)?.strip_prefix('@')?;
    parse_work(work).filter(|&work| work > 0)
}

/// The adaptive opponent at the slider's `work` on `threads`. With `clock`, its time limits
/// count on it, as the app's do ([`stop::Elapsed`]). Without one it keeps the same allowances
/// in steps alone, so that a seed reproduces its moves on any machine, as the ladder plays it.
pub fn adaptive(
    t: &GameTable,
    seed: u64,
    work: u64,
    threads: u32,
    clock: Option<std::sync::Arc<dyn stop::Clock>>,
) -> Box<dyn GameAgent + Send> {
    let settings = Settings {
        family: APP_OPPONENT,
        work,
        threads,
        miniature: None,
    };
    Box::new(Widening::new(
        LongSearch::<Small>::new(t, settings, seed).adaptive(clock),
    ))
}

/// The adaptive opponent at [`DEEP_WORK`] on every core, its time limits counted in the time
/// the human waits ([`stop::Elapsed`]), regardless of the caller's `budget`.
pub(crate) fn adaptive_searcher(
    t: &GameTable,
    seed: u64,
    _budget: Budget,
) -> Box<dyn GameAgent + Send> {
    adaptive(
        t,
        seed,
        DEEP_WORK,
        decision_threads(),
        Some(std::sync::Arc::new(stop::Elapsed)),
    )
}
