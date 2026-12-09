//! `ReplayWriter`: writes a game's replay file on a thread of its own, so that the game thread
//! never waits on the disk before it shows the player a view.
//!
//! The game thread serialises the replay at each decision and hands the bytes over with
//! [`ReplayWriter::submit`]. The writer keeps only the newest file it was handed: a burst of
//! decisions made while a write is in progress is written once, as its last decision. A write
//! that fails is journaled ([`journal::write_failed`]) and is not retried on its own. The file
//! stays pending until the next decision submits a newer one, which replaces it and is tried.
//!
//! Between flushes the file on disk can be one decision behind what the player sees. A process
//! killed in that window resumes the game one decision earlier, and the player answers that
//! decision again. [`ReplayWriter::flush`] closes the window: the game calls it at its end and
//! when its thread ends. Dropping a session closes the writer to new submissions before
//! flushing, unless a pending concession still needs to save its result. A suspended phone
//! needs nothing more, because the writer writes each submitted file at once.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use vellum_threads::{Handle, spawn_named};

use crate::journal;
use crate::ledger::{FinishedGame, Ledger};
use crate::replay::write_atomic;

/// What the writer does with each file: the file system ([`write_atomic`]), or a test's stand-in.
pub(crate) type Sink = Box<dyn FnMut(&Path, &[u8]) -> io::Result<()> + Send>;

/// The name of the thread each game's writer runs on.
const THREAD: &str = "replay writer";

/// A handle on one game's replay writer. Clones share the writer; the last one to drop writes
/// what is pending and waits for the thread to end.
#[derive(Clone)]
pub(crate) struct ReplayWriter {
    owner: Arc<Owner>,
}

/// Owns the thread, so that dropping the last handle stops and joins it.
struct Owner {
    queue: Arc<Queue>,
    thread: Mutex<Option<Handle<()>>>,
}

/// What the game thread and the writer thread share.
struct Queue {
    state: Mutex<Pending>,
    /// Signalled when a file is submitted, a write ends or the writer closes.
    changed: Condvar,
}

#[derive(Default)]
struct Pending {
    /// The newest file submitted and not yet written. A file whose write failed stays here
    /// until a newer one replaces it.
    item: Option<Write>,
    /// How many files have been submitted.
    submitted: u64,
    /// The number, counted as `submitted` counts, of the newest file the thread has tried to
    /// write, whether or not the write succeeded.
    tried: u64,
    /// Whether the newest tried write succeeded.
    written: bool,
    /// Rejects new submissions and lets the writer exit after it has tried its pending write.
    closed: bool,
    /// Set when the thread has ended, so that a flush never waits on a thread that is gone.
    ended: bool,
}

struct Write {
    path: PathBuf,
    bytes: Vec<u8>,
    completion: Option<(Arc<Ledger>, FinishedGame)>,
}

impl Write {
    fn save(&self, sink: &mut Sink) -> io::Result<()> {
        if let Some(dir) = self.path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let mut save_replay = || sink(&self.path, &self.bytes);
        match &self.completion {
            Some((ledger, game)) => ledger.save_finished(&self.path, game, save_replay),
            None => save_replay(),
        }
    }
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }
}

impl ReplayWriter {
    /// Starts a writer that writes each file to the file system ([`write_atomic`]).
    pub(crate) fn start() -> ReplayWriter {
        ReplayWriter::with_sink(Box::new(write_atomic))
    }

    /// Starts a writer that hands each file to `sink`.
    pub(crate) fn with_sink(sink: Sink) -> ReplayWriter {
        let queue = Arc::new(Queue {
            state: Mutex::new(Pending {
                written: true,
                ..Pending::default()
            }),
            changed: Condvar::new(),
        });
        let thread = {
            let queue = Arc::clone(&queue);
            spawn_named(THREAD, move || write_each(&queue, sink))
        };
        ReplayWriter {
            owner: Arc::new(Owner {
                queue,
                thread: Mutex::new(Some(thread)),
            }),
        }
    }

    /// Queues a write and its ledger completion, if any, in place of any file still pending.
    /// Returns false if the writer closed.
    pub(crate) fn submit(
        &self,
        path: &Path,
        bytes: Vec<u8>,
        completion: Option<(Arc<Ledger>, FinishedGame)>,
    ) -> bool {
        let queue = &self.owner.queue;
        let mut pending = queue.lock();
        if pending.closed {
            return false;
        }
        pending.item = Some(Write {
            path: path.to_owned(),
            bytes,
            completion,
        });
        pending.submitted += 1;
        queue.changed.notify_all();
        true
    }

    /// Waits until the newest file submitted so far has been written or has failed once, and
    /// returns whether it was written. True when nothing was ever submitted.
    pub(crate) fn flush(&self) -> bool {
        let queue = &self.owner.queue;
        let mut pending = queue.lock();
        let target = pending.submitted;
        while pending.tried < target && !pending.ended {
            pending = queue
                .changed
                .wait(pending)
                .unwrap_or_else(PoisonError::into_inner);
        }
        pending.tried >= target && pending.written
    }

    /// Refuses new submissions. The writer still processes any queued write.
    pub(crate) fn seal(&self) {
        self.owner.queue.close();
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.queue.close();
        let thread = self
            .thread
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(thread) = thread
            && thread.join().is_err()
        {
            journal::error(
                "session",
                "the replay writer panicked",
                serde_json::json!(null),
            );
        }
    }
}

/// Marks the writer ended when its thread ends, even by a panic, and wakes any flush.
struct Ended<'a>(&'a Queue);

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        self.0.lock().ended = true;
        self.0.changed.notify_all();
    }
}

/// The writer thread: writes each newest submitted file until the queue closes.
fn write_each(queue: &Queue, mut sink: Sink) {
    let _ended = Ended(queue);
    loop {
        let (number, item) = {
            let mut pending = queue.lock();
            loop {
                if pending.tried < pending.submitted
                    && let Some(item) = pending.item.take()
                {
                    break (pending.submitted, item);
                }
                if pending.closed {
                    return;
                }
                pending = queue
                    .changed
                    .wait(pending)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let result = item.save(&mut sink);
        if let Err(error) = &result {
            journal::write_failed("replay", &format!("{}: {error}", item.path.display()));
        }
        let mut pending = queue.lock();
        // A failed file stays pending, unless a newer one arrived while it was being written.
        if result.is_err() && pending.item.is_none() {
            pending.item = Some(item);
        }
        pending.tried = number;
        pending.written = result.is_ok();
        queue.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    type Calls = Arc<Mutex<Vec<(PathBuf, Vec<u8>)>>>;

    fn path(n: u8) -> PathBuf {
        PathBuf::from(format!("{n}.json"))
    }

    #[test]
    fn the_writer_coalesces_retries_at_the_next_submit_and_flushes() {
        // Ten files submitted while a write is in progress are written once, as the newest.
        let calls: Calls = Arc::default();
        let (entered, has_entered) = channel();
        let (release, released) = channel::<()>();
        let writer = {
            let calls = Arc::clone(&calls);
            let mut first = Some((entered, released));
            ReplayWriter::with_sink(Box::new(move |path, bytes| {
                if let Some((entered, released)) = first.take() {
                    entered.send(()).unwrap();
                    released.recv().unwrap();
                }
                calls
                    .lock()
                    .unwrap()
                    .push((path.to_owned(), bytes.to_vec()));
                Ok(())
            }))
        };
        assert!(writer.flush(), "nothing submitted, nothing to wait for");
        writer.submit(&path(0), vec![0], None);
        has_entered.recv().unwrap();
        for n in 1..=10 {
            writer.submit(&path(n), vec![n], None);
        }
        release.send(()).unwrap();
        assert!(writer.flush());
        assert_eq!(
            *calls.lock().unwrap(),
            [(path(0), vec![0]), (path(10), vec![10])],
            "flush returns after the newest file is written"
        );

        // A failed write stays pending, is not retried by itself, and the next submit replaces
        // it and is tried.
        let calls: Calls = Arc::default();
        let writer = {
            let calls = Arc::clone(&calls);
            ReplayWriter::with_sink(Box::new(move |path, bytes| {
                let mut calls = calls.lock().unwrap();
                calls.push((path.to_owned(), bytes.to_vec()));
                if calls.len() == 1 {
                    Err(io::Error::other("the disk is full"))
                } else {
                    Ok(())
                }
            }))
        };
        writer.submit(&path(1), vec![1], None);
        assert!(!writer.flush(), "the write failed");
        {
            let pending = writer.owner.queue.lock();
            let item = pending
                .item
                .as_ref()
                .expect("the failed file stays pending");
            assert_eq!((&item.path, &item.bytes), (&path(1), &vec![1]));
        }
        assert!(!writer.flush(), "a second flush does not retry it");
        assert_eq!(calls.lock().unwrap().len(), 1);
        writer.submit(&path(2), vec![2], None);
        assert!(writer.flush());
        assert_eq!(
            *calls.lock().unwrap(),
            [(path(1), vec![1]), (path(2), vec![2])]
        );
        assert!(writer.owner.queue.lock().item.is_none());
    }
}
