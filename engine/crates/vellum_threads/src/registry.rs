//! The registry itself: a static list of the threads `spawn_named` started and nothing has
//! joined yet.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::lock;

/// How often `join_all` looks again at threads that have not finished.
const POLL: Duration = Duration::from_millis(2);

pub(crate) struct Entry {
    pub(crate) id: u64,
    pub(crate) name: String,
    /// `None` only while `Handle::join` or `join_all` is joining the thread outside the lock.
    pub(crate) handle: Option<JoinHandle<()>>,
}

static ENTRIES: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

pub(crate) fn entries() -> MutexGuard<'static, Vec<Entry>> {
    lock(&ENTRIES)
}

pub(crate) fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Removes the entry `id` and returns its join handle, if the entry still exists.
pub(crate) fn take(id: u64) -> Option<JoinHandle<()>> {
    let mut entries = entries();
    let at = entries.iter().position(|entry| entry.id == id)?;
    entries.remove(at).handle
}

pub(crate) fn is_finished(id: u64) -> bool {
    entries()
        .iter()
        .find(|entry| entry.id == id)
        .is_none_or(|entry| entry.handle.as_ref().is_none_or(JoinHandle::is_finished))
}

/// Joins and removes every entry whose thread has finished, so the list holds only the threads
/// that still run. A finished thread's result stays with its `Handle`.
fn reap() {
    let finished: Vec<JoinHandle<()>> = {
        let mut entries = entries();
        let mut done = Vec::new();
        entries.retain_mut(|entry| {
            if entry.handle.as_ref().is_some_and(JoinHandle::is_finished) {
                done.extend(entry.handle.take());
                false
            } else {
                true
            }
        });
        done
    };
    for handle in finished {
        let _ = handle.join();
    }
}

/// The names of the threads started by `spawn_named` that are still running, in start order.
#[must_use]
pub fn running() -> Vec<String> {
    reap();
    entries().iter().map(|entry| entry.name.clone()).collect()
}

/// Waits until every registered thread has finished or `timeout` has passed, joins the ones
/// that finished, and returns the names of the ones still running at the deadline.
#[must_use]
pub fn join_all(timeout: Duration) -> Vec<String> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = running();
        if left.is_empty() || Instant::now() >= deadline {
            return left;
        }
        std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())));
    }
}
