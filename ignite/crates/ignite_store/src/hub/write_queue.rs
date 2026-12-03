//! The busy handler of the hub's connections, which lets writers that are waiting for SQLite's
//! write lock take it in the order they started waiting.
//!
//! SQLite allows one writer at a time. With `busy_timeout`, a connection that finds the write
//! lock held sleeps and retries until its timeout, and every waiter does so on its own: whoever
//! retries just after the lock is released takes it. When the hub had about 25 requests waiting
//! behind writes of a few hundred milliseconds each, a waiter could lose every retry for ten
//! seconds and fail with `database is locked`. That failed dashboard edits, machine snapshots and
//! upkeep passes alike.
//!
//! Here the waiters form a queue in this process. Only the first waiter retries, every
//! [`RETRY`]; the others sleep until they are first. A waiter leaves the queue when its
//! connection commits or rolls back (it took the lock and finished), when it gives up after
//! [`WAIT`], or when it stops asking for [`STALE`] (it took the lock without a hook running, for
//! instance for a read). A connection that finds the lock free takes it without queueing, as
//! before, so the queue only orders the writers that had to wait.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::Connection;

use crate::Result;

/// How long a writer waits for the lock before its statement fails with `database is locked`.
/// The daemon gives up on a request after 30 seconds, so a request that waited this long still
/// has time to finish and answer.
pub const WAIT: Duration = Duration::from_secs(20);

/// How often the first waiter retries.
const RETRY: Duration = Duration::from_millis(1);

/// How long a waiter may go without asking before the waiters behind it forget it. A waiter
/// normally leaves through its connection's commit or rollback hook, so this only ends the wait
/// of one that never ran a hook, such as a reader that found the database locked. Long enough
/// that a waiter the operating system did not run for a while on a loaded machine keeps its
/// place.
const STALE: Duration = Duration::from_secs(1);

/// How often a waiter that is not first wakes to record that it still waits and to check
/// whether the waiters ahead of it are still asking. Far under [`STALE`].
const WAKE: Duration = Duration::from_millis(5);

/// Makes `conn`'s waits for the write lock take their turn in this process's queue.
pub fn install(conn: &Connection) -> Result<()> {
    conn.busy_handler(Some(busy))?;
    conn.commit_hook(Some(|| {
        finished();
        false
    }))?;
    conn.rollback_hook(Some(finished))?;
    Ok(())
}

/// One waiter: its ticket and when it last asked.
struct Waiter {
    ticket: u64,
    seen: Instant,
}

/// The waiters in the order they started waiting.
#[derive(Default)]
struct Queue {
    next: u64,
    waiters: VecDeque<Waiter>,
}

impl Queue {
    const fn new() -> Self {
        Queue {
            next: 0,
            waiters: VecDeque::new(),
        }
    }

    /// Adds a waiter at the back and returns its ticket.
    fn join(&mut self, now: Instant) -> u64 {
        let ticket = self.next;
        self.next += 1;
        self.waiters.push_back(Waiter { ticket, seen: now });
        ticket
    }

    fn leave(&mut self, ticket: u64) {
        self.waiters.retain(|waiter| waiter.ticket != ticket);
    }

    /// Records that `ticket` is still waiting at `now`, forgets the waiters ahead of it that
    /// have not asked for [`STALE`], and returns whether it is first. A ticket that was itself
    /// forgotten was ahead of whoever forgot it, so it goes back to the front.
    fn first(&mut self, ticket: u64, now: Instant) -> bool {
        let Some(position) = self.waiters.iter().position(|w| w.ticket == ticket) else {
            self.waiters.push_front(Waiter { ticket, seen: now });
            return true;
        };
        self.waiters[position].seen = now;
        let mut ahead = 0;
        self.waiters.retain(|waiter| {
            if waiter.ticket == ticket {
                return true;
            }
            let earlier = ahead < position;
            ahead += 1;
            !(earlier && now.saturating_duration_since(waiter.seen) >= STALE)
        });
        self.waiters.front().is_some_and(|w| w.ticket == ticket)
    }
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
static TURN: Condvar = Condvar::new();

thread_local! {
    /// This thread's place in the queue and when it started waiting. A connection is used by one
    /// thread at a time, so the thread stands for the connection.
    static MINE: Cell<Option<(u64, Instant)>> = const { Cell::new(None) };

    /// How long this thread has waited for the write lock since [`take_waited`] last ran.
    static WAITED: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// How long this thread's connections waited for the write lock since the last call, which
/// starts the count again. The hub's slow-request log uses it to tell a request that held the
/// lock for long from one that waited behind another.
pub fn take_waited() -> Duration {
    WAITED.replace(Duration::ZERO)
}

fn add_waited(since: Instant) {
    WAITED.set(WAITED.get() + since.elapsed());
}

/// SQLite calls this each time a statement finds the database locked; `count` is how many times
/// it already did for the same statement. Returning `true` retries, `false` fails.
fn busy(count: i32) -> bool {
    let mut now = Instant::now();
    let mut queue = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
    let (ticket, start) = match MINE.get() {
        Some(mine) if count > 0 => mine,
        earlier => {
            if let Some((ticket, _)) = earlier {
                queue.leave(ticket);
            }
            let mine = (queue.join(now), now);
            MINE.set(Some(mine));
            mine
        }
    };
    loop {
        if now.saturating_duration_since(start) >= WAIT {
            queue.leave(ticket);
            MINE.set(None);
            add_waited(start);
            TURN.notify_all();
            return false;
        }
        if queue.first(ticket, now) {
            break;
        }
        queue = TURN
            .wait_timeout(queue, WAKE)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        now = Instant::now();
    }
    drop(queue);
    std::thread::sleep(RETRY);
    true
}

/// Called when this thread's connection commits or rolls back: if it waited, it took the lock
/// and is done with it, so the next waiter is first.
fn finished() {
    if let Some((ticket, start)) = MINE.take() {
        add_waited(start);
        QUEUE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .leave(ticket);
        TURN.notify_all();
    }
}

/// How many writers are waiting.
#[cfg(test)]
fn waiting() -> usize {
    QUEUE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .waiters
        .len()
}

#[cfg(test)]
#[path = "write_queue_tests.rs"]
mod tests;
