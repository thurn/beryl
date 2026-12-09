//! A process-wide registry of the named threads the client starts.
//!
//! The client starts about fifteen kinds of thread. A host that closes one library and loads
//! another has to know which of them still run, and a test has to list them, so every start goes
//! through `spawn_named`, which records the thread's name and join handle here. The registry is
//! a per-library static and is never dropped, because the library is never unloaded.
//!
//! `Handle::join` waits for one thread and removes its entry. `registry::running` lists the
//! names of the threads that have not finished, and `registry::join_all` waits for all of them
//! up to a deadline and returns the names that were still running at it.

use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

pub mod registry;

/// What a thread's closure returned, or the payload of its panic.
type Outcome<T> = Result<T, Box<dyn Any + Send>>;

/// A thread started by `spawn_named`.
///
/// Dropping the handle detaches the thread, as dropping a `JoinHandle` does, but its entry stays
/// in the registry until the thread has finished and something joins it (`registry::join_all`
/// or a later `registry::running`).
#[derive(Debug)]
pub struct Handle<T> {
    id: u64,
    result: Arc<Mutex<Option<T>>>,
}

impl<T> Handle<T> {
    /// Waits for the thread to finish and removes its entry from the registry. The error is the
    /// payload of the thread's panic, as `JoinHandle::join` gives it.
    ///
    /// # Errors
    /// When the thread panicked.
    pub fn join(self) -> Outcome<T> {
        // `registry::running` and `registry::join_all` join a finished thread themselves and
        // remove its entry, so the entry may be gone while the result is still here.
        if let Some(Err(payload)) = registry::take(self.id).map(JoinHandle::join) {
            return Err(payload);
        }
        lock(&self.result)
            .take()
            .ok_or_else(|| Box::new("the thread panicked") as Box<dyn Any + Send>)
    }

    /// Whether the thread has finished running its closure.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        registry::is_finished(self.id)
    }
}

/// Starts a thread called `name` running `f`, and records it in the registry.
///
/// # Panics
/// When the operating system cannot start the thread, as `std::thread::spawn` does.
pub fn spawn_named<T, F>(name: impl Into<String>, f: F) -> Handle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let name = name.into();
    let result = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&result);
    // The registry is locked across the start so that the entry exists before the thread can
    // finish and before anything lists the threads.
    let mut entries = registry::entries();
    let handle: JoinHandle<()> = thread::Builder::new()
        .name(name.clone())
        .spawn(move || {
            let value = f();
            *lock(&slot) = Some(value);
        })
        .unwrap_or_else(|error| panic!("cannot start thread {name}: {error}"));
    let id = registry::next_id();
    entries.push(registry::Entry {
        id,
        name,
        handle: Some(handle),
    });
    drop(entries);
    Handle { id, result }
}

/// Locks `mutex`, ignoring poisoning: a panicking thread never leaves these values half-written.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
