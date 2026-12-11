//! How many threads a long search runs while the app is animating.
//!
//! In the desktop app, the stage dropped about one frame in ten while the opponent's long
//! search ran (2 to 3 seconds on every core) and about one in a hundred otherwise. The search
//! runs at the default quality of service, below the webview's, yet a thread at the
//! user-interactive class that wakes every frame woke more than 8 ms late about 4 to 9% of the
//! time while 18 search threads ran, and as rarely as with no search (under 1%) while 6 ran.
//! A separate process made no difference. Fewer threads at all times would slow every search
//! by half or more on a loaded Mac, so the app says when its stage animates
//! ([`set_animating`]), and only then do threads beyond the first third of the cores wait.
//!
//! A tree's growth depends on nothing but itself, so which thread grows it, and when, never
//! changes the move.
//!
//! The throttle stretches a decision's wall time by an amount that depends on the animation
//! and the machine, so [`animating_for`] says how long it was on, and a decision's record can
//! take that time out.

use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Whether the app's stage is animating.
static ANIMATING: AtomicBool = AtomicBool::new(false);

/// Each time the stage started (`true`) or stopped (`false`) animating, oldest first. Only
/// real changes are kept, so the state before the first one is its opposite.
static CHANGES: Mutex<VecDeque<(Instant, bool)>> = Mutex::new(VecDeque::new());

/// How long [`CHANGES`] remembers a change: longer than any decision takes.
const REMEMBERED: Duration = Duration::from_hours(1);

/// How long a waiting thread sleeps before it looks again: a few frames.
const NAP: Duration = Duration::from_millis(5);

/// Tells long searches that the app's stage started or stopped animating.
pub fn set_animating(animating: bool) {
    let mut changes = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    if ANIMATING.swap(animating, Ordering::Relaxed) == animating {
        return;
    }
    let now = Instant::now();
    while changes
        .front()
        .is_some_and(|&(at, _)| now.saturating_duration_since(at) > REMEMBERED)
    {
        changes.pop_front();
    }
    changes.push_back((now, animating));
}

/// Whether the app last said its stage is animating ([`set_animating`]): while it is, a long
/// search runs most of its threads at a fraction of their speed.
pub fn animating() -> bool {
    ANIMATING.load(Ordering::Relaxed)
}

/// How long the throttle has been on since `since`: the part of a search's wall time in
/// which all but a third of its threads may have waited.
pub fn animating_for(since: Instant) -> Duration {
    let changes = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    let (front, back) = changes.as_slices();
    let all: Vec<(Instant, bool)> = front.iter().chain(back).copied().collect();
    animating_for_at(&all, since, Instant::now())
}

/// How long the stage animated inside `since..now`, given its `changes` (each the time the
/// stage started, `true`, or stopped, `false`, animating, oldest first, real changes only).
pub fn animating_for_at(changes: &[(Instant, bool)], since: Instant, now: Instant) -> Duration {
    // Only real changes are kept, so the state before the first is its opposite.
    let mut on = changes.first().is_some_and(|&(_, animating)| !animating);
    let mut from = since;
    let mut total = Duration::ZERO;
    for &(at, animating) in changes {
        if at > now {
            break;
        }
        if at > since {
            if on {
                total += at - from;
            }
            from = at;
        }
        on = animating;
    }
    if on && now > from {
        total += now - from;
    }
    total
}

/// The threads that may run while the stage animates: a third of the cores.
fn animating_threads() -> usize {
    thread::available_parallelism().map_or(1, |n| (n.get() / 3).max(1))
}

/// Whether worker `k` must wait.
fn held(k: usize) -> bool {
    k > 0 && ANIMATING.load(Ordering::Relaxed) && k >= animating_threads()
}

/// Runs `grow` over every item on `threads` threads, each taking the next item not yet
/// taken. `grow(item, i, held)` grows item `i` until it is done, and returns `true`, or
/// until `held()`, and returns `false`; the thread then puts the item back for a thread that
/// may run and waits until it may run again. Worker 0 is never held, so every item gets done.
///
/// Each worker runs under the calling thread's stop flag and deadline ([`crate::stop`]), and once
/// the search is asked to stop or its deadline passes, every worker ends with the items left as
/// they are.
///
/// When `grow` panics, every worker ends and `share` resumes the first panic on the calling
/// thread, so the game's session catches it and stops the game. Before, the panicking worker
/// died without counting its item as done, the others slept until it was, and the player's game
/// froze with the AI thinking until the app was quit.
pub(crate) fn share<T: Send>(
    items: &mut [T],
    threads: usize,
    grow: impl Fn(&mut T, usize, &dyn Fn() -> bool) -> bool + Sync,
) {
    let queue: Vec<Mutex<&mut T>> = items.iter_mut().map(Mutex::new).collect();
    let taken = AtomicUsize::new(0);
    let returned: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let done = AtomicUsize::new(0);
    let failed: Mutex<Option<Box<dyn Any + Send>>> = Mutex::new(None);
    let failing = AtomicBool::new(false);
    let (queue, taken, returned, done, grow) = (&queue, &taken, &returned, &done, &grow);
    let (failed, failing) = (&failed, &failing);
    let context = crate::stop::current();
    thread::scope(|scope| {
        for k in 0..threads {
            let context = context.clone();
            scope.spawn(move || {
                crate::stop::within(context, || {
                    while done.load(Ordering::Acquire) < queue.len() {
                        if crate::stop::ended() || failing.load(Ordering::Acquire) {
                            break;
                        }
                        if held(k) {
                            thread::sleep(NAP);
                            continue;
                        }
                        let next = returned.lock().expect("returned items").pop().or_else(|| {
                            let i = taken.fetch_add(1, Ordering::Relaxed);
                            (i < queue.len()).then_some(i)
                        });
                        // Every item is taken: others grow the last ones, or hold one to return.
                        let Some(i) = next else {
                            thread::sleep(NAP);
                            continue;
                        };
                        let mut item = queue[i].lock().expect("an item");
                        match catch_unwind(AssertUnwindSafe(|| grow(&mut item, i, &|| held(k)))) {
                            Ok(true) => {
                                done.fetch_add(1, Ordering::Release);
                            }
                            Ok(false) => returned.lock().expect("returned items").push(i),
                            Err(panic) => {
                                failed
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .get_or_insert(panic);
                                failing.store(true, Ordering::Release);
                                break;
                            }
                        }
                    }
                });
            });
        }
    });
    if let Some(panic) = failed.lock().unwrap_or_else(PoisonError::into_inner).take() {
        resume_unwind(panic);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holding threads while animating changes nothing an item gets: each is grown to its
    /// end exactly once, and by steps, however the threads were held between them.
    #[test]
    fn every_item_is_grown_to_its_end_while_threads_are_held() {
        let mut items = vec![0u32; 40];
        let flip = AtomicUsize::new(0);
        share(&mut items, 8, |item, _, held| {
            while *item < 500 {
                // Animates now and then, as the stage does.
                let n = flip.fetch_add(1, Ordering::Relaxed);
                set_animating(n % 300 < 150);
                if held() {
                    return false;
                }
                *item += 1;
            }
            true
        });
        set_animating(false);
        assert!(items.iter().all(|&n| n == 500));
    }

    /// An item whose growth panics ends every worker, and `share` passes the panic on to its
    /// caller instead of leaving the other workers waiting for the item forever.
    #[test]
    fn a_panicking_item_ends_the_share_with_its_panic() {
        let mut items = vec![0u32; 40];
        let shared = catch_unwind(AssertUnwindSafe(|| {
            share(&mut items, 8, |item, i, _| {
                assert!(i != 7, "item 7 cannot grow");
                *item += 1;
                true
            });
        }));
        let panic = shared.expect_err("the share panics");
        assert_eq!(
            panic.downcast_ref::<&str>(),
            Some(&"item 7 cannot grow"),
            "the panic of the item"
        );
    }

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn animating_inside_the_window_counts_in_full() {
        let t0 = Instant::now();
        let changes = [(at(t0, 200), true), (at(t0, 500), false)];
        let on = animating_for_at(&changes, t0, at(t0, 1000));
        assert_eq!(on, Duration::from_millis(300));
    }

    #[test]
    fn animating_from_before_the_window_counts_its_overlap() {
        let t0 = Instant::now();
        let changes = [(t0, true), (at(t0, 1200), false)];
        let on = animating_for_at(&changes, at(t0, 500), at(t0, 1500));
        assert_eq!(on, Duration::from_millis(700));
        // Still animating at the end of the window.
        let on = animating_for_at(&changes[..1], at(t0, 500), at(t0, 900));
        assert_eq!(on, Duration::from_millis(400));
    }

    #[test]
    fn never_animating_counts_nothing() {
        let t0 = Instant::now();
        assert_eq!(animating_for_at(&[], t0, at(t0, 1000)), Duration::ZERO);
        // Animating only before the window, or only after it.
        let changes = [(t0, true), (at(t0, 100), false), (at(t0, 2000), true)];
        let on = animating_for_at(&changes, at(t0, 500), at(t0, 1500));
        assert_eq!(on, Duration::ZERO);
    }
}
