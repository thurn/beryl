//! Faults that tests make happen once, to check how the session recovers from them. Only tests
//! call this module. It is public, not behind `#[cfg(test)]`, because the tests under `tests/`
//! and the client's tests call it, and neither can see a `pub(crate)` item.
//!
//! A fault is armed on the calling thread and carried to the game thread of the next game that
//! thread starts, so tests running in parallel in one process never set off each other's faults.

use std::cell::Cell;

thread_local! {
    /// Whether the next game this thread starts, or the game playing on this thread, panics
    /// before its stand-in's next decision.
    static PANIC_IN_NEXT_DECISION: Cell<bool> = const { Cell::new(false) };
}

/// Makes the next game started from this thread panic on its game thread just before the
/// stand-in agent (the agent that answers the human's decisions for them) decides. It panics
/// once: a game started after that one plays normally.
pub fn panic_in_next_decision() {
    PANIC_IN_NEXT_DECISION.set(true);
}

/// The faults armed on this thread, taken off it to carry to a game thread.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Armed {
    panic_in_next_decision: bool,
}

impl Armed {
    /// Takes the faults armed on the calling thread, which are no longer armed there.
    pub(crate) fn take() -> Armed {
        Armed {
            panic_in_next_decision: PANIC_IN_NEXT_DECISION.take(),
        }
    }

    /// Arms the faults on the calling thread: the game thread, as it begins.
    pub(crate) fn arm_here(self) {
        PANIC_IN_NEXT_DECISION.set(self.panic_in_next_decision);
    }
}

/// Panics if [`panic_in_next_decision`] armed a panic on this thread, and disarms it. The game
/// calls this before its stand-in decides.
pub(crate) fn before_decision() {
    let armed = PANIC_IN_NEXT_DECISION.take();
    assert!(!armed, "a test fault: a panic in the stand-in's decision");
}
