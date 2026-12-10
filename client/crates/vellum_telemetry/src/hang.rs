//! Freeze reports. A player who sees the app stop responding usually force-quits it, and a
//! killed process reaches no panic hook and no crash handler, so without this the only trace of a
//! freeze was the next launch's `last_run_clean: false`.
//!
//! The library marks each call the host makes into it with [`enter`]. A watchdog thread
//! ([`Reporter::watch_hangs`]) looks at the mark twice a second. When one call has been running
//! for [`HANG_AFTER`], it writes one Sentry event, "Vellum froze", to the spool straight away, so
//! that it is sent at the next launch even when the player then kills the app. The event names
//! the call and carries the same journal, frame log and replay attachments as a panic report. On
//! macOS it also carries the frozen thread's stack as return addresses only, with the identifiers
//! of the binaries they fall in, which Sentry symbolicates from the uploaded debug files. Reading
//! a stack's addresses copies no other memory, so no player data leaves with them.
//!
//! The watchdog counts how long a call has run, not how long since the last frame: the host draws
//! no frames while nothing moves, and that is not a freeze. When the watchdog itself wakes much
//! later than it asked to, the whole process was paused (the machine slept, or the system stopped
//! scheduling the app), so the time the call has run starts again from then.

#[cfg(target_os = "macos")]
mod mac;

use std::borrow::Cow;
use std::panic::Location;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use sentry::protocol::{DebugMeta, Event, Thread};
use serde_json::{Value, json};

use crate::crash::{AttachmentContext, Reporter, SpoolTransport, gather_from};
use crate::journal::Level;
use crate::lock;

/// How long one call into the library runs before it counts as a freeze. Long enough that a slow
/// first frame or a large load is not reported, short enough that the report is written before
/// most players give up and kill the app.
pub const HANG_AFTER: Duration = Duration::from_secs(10);

/// The longest the watchdog waits between looks at the mark.
const POLL: Duration = Duration::from_millis(500);

/// How much later than asked the watchdog may wake before it takes the process to have been
/// paused.
const PAUSED_SLACK: Duration = Duration::from_secs(2);

/// The call the library is running for the host, if any.
static BUSY: Busy = Busy {
    since_ms: AtomicU64::new(0),
    call: AtomicPtr::new(std::ptr::null_mut()),
    generation: AtomicU64::new(0),
    #[cfg(target_os = "macos")]
    thread: std::sync::atomic::AtomicU32::new(0),
};

/// The time the marks are measured from.
static EPOCH: OnceLock<Instant> = OnceLock::new();

struct Busy {
    /// When the running call started, in milliseconds since [`EPOCH`] plus one, or zero when no
    /// call is running.
    since_ms: AtomicU64,
    /// Where in the library the running call came in.
    call: AtomicPtr<Location<'static>>,
    /// Counts calls, so that the watchdog reports a call once and can tell one call from the
    /// next.
    generation: AtomicU64,
    /// The Mach port of the thread that made the running call.
    #[cfg(target_os = "macos")]
    thread: std::sync::atomic::AtomicU32,
}

fn now_ms() -> u64 {
    let epoch = EPOCH.get_or_init(Instant::now);
    u64::try_from(epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Marks the call that came in at `call` as running until the returned guard drops. A call made
/// while another runs, on the same thread, restores the outer call's mark when it returns.
#[must_use]
pub fn enter(call: &'static Location<'static>) -> Call {
    let previous_call = BUSY
        .call
        .swap(std::ptr::from_ref(call).cast_mut(), Ordering::Relaxed);
    BUSY.generation.fetch_add(1, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    BUSY.thread.store(mac::this_thread(), Ordering::Relaxed);
    let previous_since = BUSY.since_ms.swap(now_ms() + 1, Ordering::Release);
    Call {
        previous_since,
        previous_call,
    }
}

/// The running call's mark, which [`enter`] gives: dropping it says the call returned.
pub struct Call {
    previous_since: u64,
    previous_call: *mut Location<'static>,
}

impl Drop for Call {
    fn drop(&mut self) {
        BUSY.since_ms.store(self.previous_since, Ordering::Release);
        BUSY.call.store(self.previous_call, Ordering::Relaxed);
        BUSY.generation.fetch_add(1, Ordering::Relaxed);
    }
}

/// The watchdog thread. Dropping it stops the thread and waits for it, so that a library swap
/// that unloads the client leaves no thread running its code.
pub struct HangWatch {
    stop: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for HangWatch {
    fn drop(&mut self) {
        let (stopped, wake) = &*self.stop;
        *lock(stopped) = true;
        wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Reporter {
    /// Starts the watchdog, which reports a call into the library that has run for `after`
    /// ([`HANG_AFTER`] in the app). `None` when its thread cannot be started.
    #[must_use]
    pub fn watch_hangs(&self, after: Duration) -> Option<HangWatch> {
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let watchdog = Watchdog {
            after,
            poll: POLL.min(after / 4),
            transport: Arc::clone(&self.transport),
            attachments: Arc::clone(&self.attachments),
            release: self.client.options().release.clone(),
            environment: self.client.options().environment.clone(),
        };
        let stopping = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("hang-watch".to_owned())
            .spawn(move || watchdog.run(&stopping))
            .ok()?;
        Some(HangWatch {
            stop,
            thread: Some(thread),
        })
    }
}

/// The frozen thread's stack and the binaries that symbolicate it, where this platform can read
/// another thread's stack.
#[cfg(target_os = "macos")]
fn frozen_stack() -> Option<(Thread, DebugMeta)> {
    mac::stack(BUSY.thread.load(Ordering::Relaxed)).map(mac::Stack::into_sentry)
}

#[cfg(not(target_os = "macos"))]
fn frozen_stack() -> Option<(Thread, DebugMeta)> {
    None
}

/// What the watchdog thread needs to notice a freeze and write its report.
struct Watchdog {
    after: Duration,
    poll: Duration,
    transport: Arc<SpoolTransport>,
    attachments: Arc<AttachmentContext>,
    release: Option<Cow<'static, str>>,
    environment: Option<Cow<'static, str>>,
}

impl Watchdog {
    fn run(&self, stop: &(Mutex<bool>, Condvar)) {
        let (stopped, wake) = stop;
        let mut last_wake = Instant::now();
        // The call the process was last paused in, and when that pause ended.
        let mut paused: Option<(u64, u64)> = None;
        // The call already reported, and when it started.
        let mut reported: Option<(u64, u64)> = None;
        loop {
            let held = lock(stopped);
            if *held {
                return;
            }
            let (held, _) = wake
                .wait_timeout(held, self.poll)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *held {
                return;
            }
            drop(held);
            let checked_at = Instant::now();
            let was_paused = checked_at.duration_since(last_wake) > self.poll + PAUSED_SLACK;
            last_wake = checked_at;
            let since = BUSY.since_ms.load(Ordering::Acquire);
            let generation = BUSY.generation.load(Ordering::Relaxed);
            let now = now_ms();
            if let Some((call, started)) = reported
                && (since == 0 || call != generation)
            {
                (self.attachments.inner.journal)(
                    Level::Info,
                    "the frozen call returned",
                    json!({ "seconds": now.saturating_sub(started) / 1000 }),
                );
                reported = None;
            }
            if since == 0 {
                continue;
            }
            if was_paused {
                paused = Some((generation, now));
            }
            let counted_from = match paused {
                Some((call, resumed)) if call == generation => resumed.max(since - 1),
                _ => since - 1,
            };
            let running = Duration::from_millis(now.saturating_sub(counted_from));
            if running < self.after || reported.is_some() {
                continue;
            }
            reported = Some((generation, since - 1));
            self.report(running);
        }
    }

    /// Writes the freeze report for the running call, which has run for `running`.
    fn report(&self, running: Duration) {
        let call = BUSY.call.load(Ordering::Relaxed);
        // SAFETY: `enter` stores only `&'static Location`s, or null.
        #[expect(unsafe_code, reason = "reads back a pointer made from a &'static")]
        let call = unsafe { call.as_ref() }.map_or_else(
            || "unknown".to_owned(),
            |location| format!("{}:{}", location.file(), location.line()),
        );
        // With a stack, Sentry groups freezes by where the thread was stuck. Without one, the
        // call that froze is the best grouping there is.
        let (thread, debug_meta, fingerprint) = match frozen_stack() {
            Some((thread, debug_meta)) => (thread, debug_meta, Vec::new()),
            None => (
                Thread {
                    crashed: true,
                    ..Thread::default()
                },
                DebugMeta::default(),
                vec!["vellum-freeze".into(), call.clone().into()],
            ),
        };
        let event = Event {
            message: Some("Vellum froze".to_owned()),
            level: sentry::Level::Error,
            platform: "native".into(),
            release: self.release.clone(),
            environment: self.environment.clone(),
            timestamp: SystemTime::now(),
            tags: [
                ("hang".to_owned(), "true".to_owned()),
                ("hang_call".to_owned(), call.clone()),
            ]
            .into(),
            threads: vec![thread].into(),
            debug_meta: Cow::Owned(debug_meta),
            fingerprint: if fingerprint.is_empty() {
                Event::default().fingerprint
            } else {
                fingerprint.into()
            },
            ..Event::default()
        };
        let Ok(Value::Object(mut event)) = serde_json::to_value(event) else {
            return;
        };
        if let Value::Object(extra) = event
            .entry("extra")
            .or_insert_with(|| Value::Object(serde_json::Map::new()))
        {
            extra.insert("hang_seconds".to_owned(), json!(running.as_secs()));
        }
        let gathered = gather_from(&self.attachments);
        let attachments: Vec<_> = gathered.attachments.iter().collect();
        let written = self.transport.write_event(event, &attachments);
        (self.attachments.inner.journal)(
            Level::Warn,
            "a call into the library has not returned, so it was reported as a freeze",
            json!({ "call": call, "seconds": running.as_secs(), "written": written }),
        );
    }
}
