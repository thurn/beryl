//! A stop request and a deadline for the search in progress on this thread.
//!
//! A game's thread can be asked to stop while its agent searches: the player closed the app, or
//! the library is being closed, and whoever closes waits for the game thread to end. A search
//! of the app's opponent runs for seconds, so it must notice the request between iterations,
//! not at its end. [`while_stoppable`] installs a game's stop flag on the calling thread for one
//! search; the search reads it between iterations of each tree and before each step of a turn
//! search, and its worker threads install the same flag ([`current`]).
//!
//! A stopped search returns early with whatever its trees hold, as if its budget ran out. That
//! move depends on timing, so its caller must not play it: a game that finds its stop flag set
//! after a decision discards the decision. A search that is never stopped reads the flag and
//! changes nothing, so a seed still makes the same move.
//!
//! A deadline ([`while_timed`]) ends a search the same way, but its move is meant to be played:
//! an AI seat of an interactive game with more than two players answers within a time limit
//! rather than after a number of engine steps, and plays the best candidate its search found
//! by then. Only interactive games set one. Tournaments, fixtures and tests never do, so their
//! moves still depend on the seed alone, and a replay records the moves a deadline chose.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// What a search measures its thinking time with. The app's is [`Wall`]; a test gives one
/// whose time does not depend on the machine's speed.
pub trait Clock: Send + Sync {
    /// The time on this clock: any origin, never going back.
    fn now(&self) -> Duration;

    /// The thinking time from `start`, an earlier reading of [`Clock::now`], until now.
    fn since(&self, start: Duration) -> Duration {
        self.now().saturating_sub(start)
    }
}

/// Wall time, less the time the app's stage animated ([`crate::pace::animating_for`]): while
/// it animates, all but a third of a search's threads wait, so that time is not counted
/// against a deadline.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wall;

/// The origin of [`Wall`]'s readings.
static ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);

impl Clock for Wall {
    fn now(&self) -> Duration {
        ORIGIN.elapsed()
    }

    fn since(&self, start: Duration) -> Duration {
        let wall = self.now().saturating_sub(start);
        wall.saturating_sub(crate::pace::animating_for(*ORIGIN + start))
    }
}

/// Wall time with nothing taken out: the time a player waits, animations included. The
/// adaptive opponent ([`crate::ADAPTIVE`]) counts its limits on it, because what it limits is
/// how long the human waits for an answer, whatever the stage does meanwhile. Every other
/// agent with a deadline keeps [`Wall`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Elapsed;

impl Clock for Elapsed {
    fn now(&self) -> Duration {
        ORIGIN.elapsed()
    }
}

/// A time limit on one decision's search, counted on `clock` from when it was set.
#[derive(Clone)]
pub struct Deadline {
    clock: Arc<dyn Clock>,
    start: Duration,
    limit: Duration,
}

impl std::fmt::Debug for Deadline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deadline")
            .field("start", &self.start)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

impl Deadline {
    /// A deadline `limit` from now on `clock`.
    pub fn starting(clock: Arc<dyn Clock>, limit: Duration) -> Deadline {
        let start = clock.now();
        Deadline {
            clock,
            start,
            limit,
        }
    }

    /// A deadline `limit` after `start`, an earlier reading of `clock`: a limit counted from
    /// when the decision began rather than from now, so that every part of the decision's
    /// search shares one origin.
    pub fn since(clock: Arc<dyn Clock>, start: Duration, limit: Duration) -> Deadline {
        Deadline {
            clock,
            start,
            limit,
        }
    }

    /// The same start and clock with the time limit `limit`, or this one's if it is shorter.
    #[must_use]
    pub fn at_most(&self, limit: Duration) -> Deadline {
        Deadline {
            limit: self.limit.min(limit),
            ..self.clone()
        }
    }

    /// The time limit, counted from the deadline's start.
    pub fn limit(&self) -> Duration {
        self.limit
    }

    /// The same start and clock with `num / den` of the time limit: the part of a decision's
    /// time that one phase of its search may spend, as a step budget gives that phase the
    /// same part of its steps.
    #[must_use]
    pub fn part(&self, num: u32, den: u32) -> Deadline {
        Deadline {
            limit: self.limit * num / den.max(1),
            ..self.clone()
        }
    }

    /// Whether the time is up.
    pub fn passed(&self) -> bool {
        self.clock.since(self.start) >= self.limit
    }
}

/// The time limit an agent gives each of its decisions, and the clock it is counted on.
#[derive(Clone)]
pub struct Timing {
    pub limit: Duration,
    pub clock: Arc<dyn Clock>,
}

impl Timing {
    /// `limit` a decision in wall time, less the time the app's stage animated ([`Wall`]).
    pub fn wall(limit: Duration) -> Timing {
        Timing {
            limit,
            clock: Arc::new(Wall),
        }
    }

    /// The deadline of a decision that starts now.
    pub fn start(&self) -> Deadline {
        Deadline::starting(Arc::clone(&self.clock), self.limit)
    }
}

impl std::fmt::Debug for Timing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Timing")
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

/// A thread's stop flag and deadline.
#[derive(Clone, Debug, Default)]
pub(crate) struct Context {
    flag: Option<Arc<AtomicBool>>,
    deadline: Option<Deadline>,
}

thread_local! {
    static CONTEXT: RefCell<Context> = RefCell::new(Context::default());
}

/// Puts back the context a thread had before [`while_stoppable`] or [`while_timed`], even when
/// its search panics, so that a caught panic leaves no flag or deadline behind.
struct Restore(Option<Context>);

impl Drop for Restore {
    fn drop(&mut self) {
        let before = self.0.take().unwrap_or_default();
        CONTEXT.with(|cell| cell.replace(before));
    }
}

/// Runs `f` with `context` installed on this thread, then restores the context before it.
pub(crate) fn within<R>(context: Context, f: impl FnOnce() -> R) -> R {
    let _restore = Restore(Some(CONTEXT.with(|cell| cell.replace(context))));
    f()
}

/// Runs `f` with `flag` as this thread's stop flag, and then restores the flag before it.
pub fn while_stoppable<R>(flag: Option<Arc<AtomicBool>>, f: impl FnOnce() -> R) -> R {
    let context = Context { flag, ..current() };
    within(context, f)
}

/// Runs `f` with `deadline` as this thread's deadline, and then restores the deadline before it.
pub fn while_timed<R>(deadline: Option<Deadline>, f: impl FnOnce() -> R) -> R {
    let context = Context {
        deadline,
        ..current()
    };
    within(context, f)
}

/// This thread's stop flag and deadline, for a search to install on the worker threads it
/// starts ([`within`]).
pub(crate) fn current() -> Context {
    CONTEXT.with(|cell| cell.borrow().clone())
}

/// Runs `f` with `num / den` of this thread's time limit as its deadline ([`Deadline::part`]),
/// or as it is when the thread has no deadline.
pub(crate) fn in_part<R>(num: u32, den: u32, f: impl FnOnce() -> R) -> R {
    match CONTEXT.with(|cell| cell.borrow().deadline.clone()) {
        Some(deadline) => while_timed(Some(deadline.part(num, den)), f),
        None => f(),
    }
}

/// Runs `f` with this thread's deadline cut to `limit` from the same start
/// ([`Deadline::at_most`]), or as it is when the thread has no deadline.
pub(crate) fn at_most<R>(limit: Duration, f: impl FnOnce() -> R) -> R {
    match CONTEXT.with(|cell| cell.borrow().deadline.clone()) {
        Some(deadline) => while_timed(Some(deadline.at_most(limit)), f),
        None => f(),
    }
}

/// Whether a search whose deadline passed has too little to go on: some candidate got no
/// completed iteration or world (`visits` per candidate). Its caller then plays the rollout
/// policy's choice. A search with no deadline, or with time left, is never starved, so a seed
/// still makes the same move.
pub(crate) fn starved(visits: impl IntoIterator<Item = u32>) -> bool {
    expired() && visits.into_iter().any(|n| n == 0)
}

/// Whether the search on this thread has been asked to stop, and its move is to be discarded.
pub(crate) fn requested() -> bool {
    CONTEXT.with(|cell| {
        cell.borrow()
            .flag
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    })
}

/// Whether this thread's deadline has passed, and its search is to play the best it found.
pub(crate) fn expired() -> bool {
    CONTEXT.with(|cell| {
        cell.borrow()
            .deadline
            .as_ref()
            .is_some_and(Deadline::passed)
    })
}

/// Whether the search on this thread must stop growing: it was asked to stop
/// ([`requested`]), or its deadline passed ([`expired`]).
pub(crate) fn ended() -> bool {
    requested() || expired()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clock that stands still at what the test sets.
    struct Still(std::sync::Mutex<Duration>);

    impl Clock for Still {
        fn now(&self) -> Duration {
            *self.0.lock().expect("the time")
        }
    }

    /// A deadline ends a search without asking to discard its move, and a stop request is
    /// still told apart from it.
    #[test]
    fn a_deadline_ends_the_search_without_a_stop_request() {
        let clock = Arc::new(Still(std::sync::Mutex::new(Duration::ZERO)));
        let deadline = Deadline::starting(clock.clone(), Duration::from_millis(100));
        while_timed(Some(deadline.clone()), || {
            assert!(!ended());
            *clock.0.lock().expect("the time") = Duration::from_millis(60);
            assert!(!expired());
            assert!(deadline.part(1, 2).passed());
            *clock.0.lock().expect("the time") = Duration::from_millis(100);
            assert!(expired() && ended() && !requested());
            let flag = Arc::new(AtomicBool::new(true));
            while_stoppable(Some(flag), || assert!(requested() && expired()));
            assert!(!requested());
        });
        assert!(!ended());
    }
}
