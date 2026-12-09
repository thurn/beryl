//! A stop request for the search in progress on this thread.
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

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local! {
    static FLAG: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Puts back the stop flag a thread had before [`while_stoppable`], even when its search
/// panics, so that a caught panic leaves no flag behind.
struct Restore(Option<Arc<AtomicBool>>);

impl Drop for Restore {
    fn drop(&mut self) {
        let before = self.0.take();
        FLAG.with(|cell| cell.replace(before));
    }
}

/// Runs `f` with `flag` as this thread's stop flag, and then restores the flag before it.
pub fn while_stoppable<R>(flag: Option<Arc<AtomicBool>>, f: impl FnOnce() -> R) -> R {
    let _restore = Restore(FLAG.with(|cell| cell.replace(flag)));
    f()
}

/// This thread's stop flag, for a search to install on the worker threads it starts.
pub(crate) fn current() -> Option<Arc<AtomicBool>> {
    FLAG.with(|cell| cell.borrow().clone())
}

/// Whether the search on this thread has been asked to stop.
pub(crate) fn requested() -> bool {
    FLAG.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    })
}
