//! The checks a running verb has found failing before it replies.
//!
//! `ignite check`, `ignite test` and `ignite land` run every family of checks to the end, because
//! a landing compares the whole set of failures with the staging baseline. A family that fails in
//! the first minutes would otherwise stay unseen until the slowest family ends. Each failure is
//! recorded on the activity as it is confirmed, sent to the activity's observers as a progress
//! line `failed <check>`, and listed in the activity's [`View::failed`](super::View::failed), which
//! the reply of a caller that stopped waiting shows.

use super::{Activity, current, lock};

/// The progress line that says `check` failed, as observers hear it.
pub fn line(check: &str) -> String {
    format!("failed {check}")
}

impl Activity {
    /// Records that `check` failed and tells the observers once. A check already recorded is
    /// ignored.
    pub fn note_failed(&self, check: &str) {
        let mut state = lock(&self.state);
        if state.finished || state.failed.iter().any(|known| known == check) {
            return;
        }
        state.failed.push(check.to_owned());
        let text = line(check);
        state.observers.retain(|o| o.send(text.clone()).is_ok());
    }

    /// The checks recorded as failing so far, in the order they were found.
    pub fn failed(&self) -> Vec<String> {
        lock(&self.state).failed.clone()
    }
}

/// Records that `check` failed on the calling thread's work, without stopping it. Does nothing on
/// a thread with no activity.
pub fn note_failed(check: &str) {
    if let Some(activity) = current() {
        activity.note_failed(check);
    }
}
