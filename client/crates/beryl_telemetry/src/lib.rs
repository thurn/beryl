//! The one path by which the client sends data off the machine, other than card image
//! downloads: crash reports to Sentry, analytics events to `PostHog`, and replays and bug reports to
//! the intake Worker.
//!
//! Crash reports for Rust panics are made by [`crash`], and minidumps of native crashes on the
//! desktop by [`minidump`].
//!
//! Everything goes through the spool ([`spool`]), a folder of items waiting to be sent, and one
//! uploader thread named `telemetry` that sends them. Nothing is written or sent that the
//! player's [`Consent`] forbids, except a bug report, which the player sends on purpose. A failing
//! network never shows the player anything: every drop and every give-up is journaled, and an
//! item that could not be sent waits for the next attempt or the next start.
//!
//! [`Telemetry`]'s methods return at once, so no frame waits on the disk or the network, except
//! [`Telemetry::flush`], which waits as long as it is told to.

pub mod bugs;
pub mod clock;
pub mod consent;
pub mod constants;
pub mod crash;
pub mod event;
pub mod facts;
pub mod identity;
pub mod journal;
pub mod minidump;
pub mod receipt;
pub mod replay;
pub mod spool;
pub mod state;
pub mod uploader;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub use crate::clock::{Clock, FakeClock, SystemClock};
pub use crate::consent::Consent;
use crate::consent::LiveConsent;
pub use crate::constants::Urls;
use crate::constants::{BATCH_EVENTS, BATCH_INTERVAL, FIRST_DELAY, MAX_DELAY};
pub use crate::crash::{CrashReports, Reporter};
pub use crate::event::{Event, FIRST_HOUR_TENTHS};
pub use crate::facts::Facts;
pub use crate::identity::InstallId;
pub use crate::journal::{Journal, Level};
pub use crate::receipt::{Receipt, ReceiptStatus, receipts};
pub use crate::replay::Replays;
pub use crate::spool::{Caps, Entry, Headers, Item, Kind, Spool};
pub use crate::state::State;
pub use crate::uploader::{Outcome, Sender, Senders};

/// What [`Telemetry::start_with`] may replace: the clock, the senders, the spool's caps and
/// the journal.
pub struct Options {
    pub clock: Arc<dyn Clock>,
    pub senders: Senders,
    pub caps: Caps,
    pub journal: Journal,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            clock: Arc::new(SystemClock::default()),
            senders: Senders::standard(),
            caps: Caps::default(),
            journal: journal::stderr(),
        }
    }
}

/// What the uploader has done, for tests and diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// How many sends it has attempted.
    pub attempts: u64,
    /// For each kind, indexed by [`Kind::index`], the wait chosen after its last failed send,
    /// or `None` after a success.
    pub waits: [Option<Duration>; 5],
}

/// The handle the app holds. Dropping it stops the uploader after its current send.
pub struct Telemetry {
    inner: Arc<Inner>,
}

struct Inner {
    data: PathBuf,
    spool: Spool,
    consent: LiveConsent,
    /// The install id, while either switch is on.
    install_id: Mutex<Option<InstallId>>,
    urls: Urls,
    /// The common properties every event carries.
    facts: Mutex<Facts>,
    /// Tenths of a minute of matches played on this install, for the first-hour rule.
    match_tenths: AtomicU64,
    /// How many receipts this run has kept, so the app can notice a new one without reading
    /// the receipts folder every frame.
    receipts_kept: AtomicU64,
    clock: Arc<dyn Clock>,
    senders: Senders,
    journal: Journal,
    /// Removes this machine's home folder, user name and host name from text-sourced fields.
    scrubber: beryl_shell::Scrubber,
    /// Held while today's count of crash items is read and saved.
    crash_count: Mutex<()>,
    /// The frame log file written by this run, read without waiting by a panic hook.
    frame_log: Mutex<Option<PathBuf>>,
    /// The current game's replay file on disk, read without waiting by a panic hook.
    replay: Mutex<Option<PathBuf>>,
    pending: Mutex<Pending>,
    signal: Mutex<Signal>,
    wake: Condvar,
}

/// What the app has handed over that is not on disk yet.
#[derive(Default)]
struct Pending {
    batch: Vec<Value>,
    /// When the batch's first event arrived.
    batch_started: Option<Duration>,
    items: Vec<(Kind, Headers, Vec<u8>)>,
    /// Stalled games whose replays still need to be scrubbed and attached.
    stalls: Vec<crash::StallReport>,
    /// Bug report folders to scan and bundle on the uploader thread: `(folder, commit, archiver)`.
    bug_folders: Vec<(PathBuf, String, bugs::Archiver)>,
}

/// What passes between the app's thread and the uploader.
#[derive(Default)]
struct Signal {
    woken: bool,
    stop: bool,
    /// Counts flushes asked for.
    requested: u64,
    /// The last flush count the uploader has finished a pass for.
    completed: u64,
    status: Status,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Telemetry {
    /// Starts the uploader over the spool in the data folder `data`, sending to `urls`.
    #[must_use]
    pub fn start(data: PathBuf, consent: Consent, urls: Urls) -> Self {
        Self::start_with(data, consent, urls, Options::default())
    }

    /// [`Telemetry::start`], with a clock, senders or caps of the caller's own.
    #[must_use]
    pub fn start_with(data: PathBuf, consent: Consent, urls: Urls, options: Options) -> Self {
        let inner = Inner::new(data, consent, urls, options);
        inner.apply_identity(consent);
        let thread = Arc::clone(&inner);
        let started = std::thread::Builder::new()
            .name("telemetry".to_owned())
            .spawn(move || thread.run());
        if let Err(error) = started {
            (inner.journal)(
                Level::Error,
                "the uploader did not start, so nothing is sent this run",
                json!({ "error": error.to_string() }),
            );
        }
        Self { inner }
    }

    /// The common properties events carry now.
    #[must_use]
    pub fn facts(&self) -> Facts {
        lock(&self.inner.facts).clone()
    }

    /// The data folder the spool is in.
    #[must_use]
    pub fn data(&self) -> &Path {
        &self.inner.data
    }

    /// The spool, for listing what waits to be sent.
    #[must_use]
    pub fn spool_folder(&self) -> &Spool {
        &self.inner.spool
    }

    /// Where items are sent.
    #[must_use]
    pub fn urls(&self) -> &Urls {
        &self.inner.urls
    }

    /// The consent in force.
    #[must_use]
    pub fn consent(&self) -> Consent {
        self.inner.consent.get()
    }

    /// The install id, which exists while "Collect crash reports" or "Collect gameplay logs"
    /// is on, for analytics events and crash reports to carry.
    #[must_use]
    pub fn install_id(&self) -> Option<InstallId> {
        lock(&self.inner.install_id).clone()
    }

    /// What the uploader has done so far.
    #[must_use]
    pub fn status(&self) -> Status {
        lock(&self.inner.signal).status.clone()
    }

    /// Changes the common properties that later events carry, such as the tier or the input
    /// kind.
    pub fn update_facts(&self, change: impl FnOnce(&mut Facts)) {
        change(&mut lock(&self.inner.facts));
    }

    /// How many receipts the uploader has kept since this handle started.
    #[must_use]
    pub fn receipts_kept(&self) -> u64 {
        self.inner.receipts_kept.load(Ordering::Acquire)
    }

    /// The tenths of a minute of matches played on this install, read from [`State`] at start.
    #[must_use]
    pub fn match_tenths(&self) -> u64 {
        self.inner.match_tenths.load(Ordering::Acquire)
    }

    /// Replaces the count of tenths of a minute of matches that the first-hour rule reads.
    /// Whoever counts the minutes also saves them in [`State`].
    pub fn set_match_tenths(&self, tenths: u64) {
        self.inner.match_tenths.store(tenths, Ordering::Release);
    }

    /// Updates [`Self::match_tenths`] and writes it to [`State`] under the state lock so it
    /// does not race with crash counting.
    pub fn save_match_tenths(&self, tenths: u64) -> std::io::Result<()> {
        self.set_match_tenths(tenths);
        let _guard = lock(&self.inner.crash_count);
        let mut state = State::load(&self.inner.data);
        state.match_tenths = tenths;
        state.save(&self.inner.data)
    }

    /// Records the path of this run's frame log file, so a crash report can attach its tail.
    pub fn set_frame_log(&self, path: Option<PathBuf>) {
        *lock(&self.inner.frame_log) = path;
    }

    /// Records the path of the current game's replay file, or `None` when no game is in
    /// progress, so a crash report can attach it.
    pub fn set_replay(&self, path: Option<PathBuf>) {
        *lock(&self.inner.replay) = path;
    }
    /// Queues `event` with the common properties, the install id as its `distinct_id`, and the
    /// properties that tell `PostHog` to store no IP address and look up no location. Nothing
    /// happens while gameplay logs are off, when analytics has no destination, when there is no
    /// install id, or after the first hour of matches for an event that is not
    /// [`Event::always_sent`].
    pub fn record(&self, event: &Event) {
        if !event.always_sent() && self.match_tenths() >= FIRST_HOUR_TENTHS {
            return;
        }
        let Some(install_id) = self.install_id() else {
            return;
        };
        let mut properties = lock(&self.inner.facts).properties();
        properties.extend(event.properties());
        for key in ["game", "cpu_brand", "adapter_name"] {
            if let Some(Value::String(text)) = properties.get_mut(key) {
                *text = self.inner.scrubber.scrub(text);
            }
        }
        properties.insert("$ip".to_owned(), Value::Null);
        properties.insert("$geoip_disable".to_owned(), Value::Bool(true));
        self.record_analytics(json!({
            "event": event.name(),
            "distinct_id": install_id.as_str(),
            "properties": properties,
        }));
    }

    /// Queues one `PostHog` event, a JSON object with `event`, `distinct_id` and `properties`.
    /// Events are written as one item every 30 seconds, at 50 events, or at a flush. Nothing
    /// happens while gameplay logs are off or analytics has no destination.
    pub fn record_analytics(&self, event: Value) {
        let inner = &*self.inner;
        if !inner.consent.get().may_write(Kind::Analytics)
            || !destination_on(&inner.urls, Kind::Analytics)
        {
            return;
        }
        let wake = {
            let mut pending = lock(&inner.pending);
            if pending.batch.is_empty() {
                pending.batch_started = Some(inner.clock.now());
            }
            pending.batch.push(event);
            pending.batch.len() == 1 || pending.batch.len() >= BATCH_EVENTS
        };
        if wake {
            inner.wake();
        }
    }

    /// Queues an item to be written to the spool and sent, and says whether it was queued: not
    /// when consent forbids its kind or its kind has no destination.
    pub fn spool(&self, kind: Kind, headers: Headers, body: Vec<u8>) -> bool {
        self.inner.spool(kind, headers, body)
    }

    /// Scans `folder` for completed bug reports without receipts, scrubs their text files,
    /// bundles each into a version 2 ZIP, and spools them for the Worker. Returns how many
    /// reports were queued.
    #[must_use]
    pub fn queue_reports(&self, folder: &Path, commit: &str) -> usize {
        bugs::queue_reports(self, folder, commit)
    }

    /// [`Telemetry::queue_reports`], scrubbing with `scrubber`.
    #[must_use]
    pub fn queue_reports_with(
        &self,
        folder: &Path,
        commit: &str,
        scrubber: &beryl_shell::Scrubber,
    ) -> usize {
        bugs::queue_reports_with(self, folder, commit, scrubber)
    }

    /// Schedules a scan of `folder` on the uploader thread using `archiver`, so the calling frame
    /// never waits on disk reads or ZIP compression. Does nothing when the Worker has no
    /// destination.
    pub fn scan_reports(&self, folder: PathBuf, commit: String, archiver: bugs::Archiver) {
        if !self.inner.urls.worker_on() {
            return;
        }
        {
            let mut pending = lock(&self.inner.pending);
            if !pending
                .bug_folders
                .iter()
                .any(|(f, c, _)| f == &folder && c == &commit)
            {
                pending.bug_folders.push((folder, commit, archiver));
            }
        }
        self.inner.wake();
    }

    /// Applies a new consent at once: forgets queued events and items it forbids, deletes the
    /// spool's items it forbids (a crash report held for an answer is deleted by a "No"), and
    /// lets the uploader send what it now allows. Bug reports and receipts are never deleted.
    /// The install id is made when either switch is on and deleted when both are off.
    pub fn set_consent(&self, consent: Consent) {
        let inner = &*self.inner;
        inner.consent.set(consent);
        inner.apply_identity(consent);
        {
            let mut pending = lock(&inner.pending);
            if !consent.may_write(Kind::Analytics) {
                pending.batch.clear();
                pending.batch_started = None;
            }
            pending
                .items
                .retain(|(kind, _, _)| consent.may_write(*kind));
            if !consent.may_send(Kind::Envelope) {
                pending.stalls.clear();
            }
        }
        let removed = inner.spool.remove_where(|kind| !consent.may_write(kind));
        if removed > 0 {
            (inner.journal)(
                Level::Info,
                "deleted spooled items the new consent forbids",
                json!({ "items": removed }),
            );
        }
        inner.wake();
    }

    /// Writes everything queued to the spool, then gives the uploader at most `wait` to send
    /// what it can. The app calls it at exit with [`constants::EXIT_FLUSH`]; what is left is sent
    /// at the next start.
    pub fn flush(&self, wait: Duration) {
        let deadline = Instant::now() + wait;
        let inner = &*self.inner;
        inner.write_pending(true);
        let mut signal = lock(&inner.signal);
        signal.requested += 1;
        signal.woken = true;
        let asked = signal.requested;
        inner.wake.notify_all();
        while signal.completed < asked {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            signal = inner
                .wake
                .wait_timeout(signal, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        lock(&self.inner.signal).stop = true;
        self.inner.wake.notify_all();
    }
}

/// Whether `kind` has somewhere to go. Minidumps go to Sentry with the envelopes.
fn destination_on(urls: &Urls, kind: Kind) -> bool {
    match kind {
        Kind::Analytics => urls.analytics_on(),
        Kind::Envelope => urls.sentry().is_some(),
        Kind::Minidump => minidump::CAPTURE_SUPPORTED && urls.sentry().is_some(),
        Kind::Replay | Kind::Bundle => urls.worker_on(),
    }
}

/// The uploader's own record of each kind's failures.
#[derive(Default)]
struct Backoff {
    /// The last wait chosen by doubling.
    delay: [Option<Duration>; 5],
    /// When the next attempt may be made.
    due: [Option<Duration>; 5],
}

impl Inner {
    /// The shared state of a spool over the data folder `data`, with no uploader and no install
    /// id yet.
    fn new(data: PathBuf, consent: Consent, urls: Urls, options: Options) -> Arc<Self> {
        let match_tenths = State::load(&data).match_tenths;
        let scrubber = beryl_shell::Scrubber::for_machine(&data);
        Arc::new(Self {
            spool: Spool::new(&data, options.caps).with_journal(Arc::clone(&options.journal)),
            data,
            consent: LiveConsent::new(consent),
            install_id: Mutex::new(None),
            urls,
            facts: Mutex::new(Facts::machine()),
            match_tenths: AtomicU64::new(match_tenths),
            receipts_kept: AtomicU64::new(0),
            clock: options.clock,
            senders: options.senders,
            journal: options.journal,
            scrubber,
            crash_count: Mutex::new(()),
            frame_log: Mutex::new(None),
            replay: Mutex::new(None),
            pending: Mutex::new(Pending::default()),
            signal: Mutex::new(Signal::default()),
            wake: Condvar::new(),
        })
    }

    /// Whether consent allows writing `kind` and it has a destination.
    fn may_spool(&self, kind: Kind) -> bool {
        self.consent.get().may_write(kind) && destination_on(&self.urls, kind)
    }

    /// [`Telemetry::spool`].
    fn spool(&self, kind: Kind, headers: Headers, body: Vec<u8>) -> bool {
        if !self.may_spool(kind) {
            return false;
        }
        lock(&self.pending).items.push((kind, headers, body));
        self.wake();
        true
    }

    /// Makes or reads the install id while either switch is on, and deletes it when both are
    /// off.
    fn apply_identity(&self, consent: Consent) {
        let mut held = lock(&self.install_id);
        if consent.crash_reports || consent.gameplay_logs {
            if held.is_none() {
                match InstallId::load_or_create(&self.data) {
                    Ok(id) => *held = Some(id),
                    Err(error) => (self.journal)(
                        Level::Warn,
                        "the install id could not be made, so events carry none this run",
                        json!({ "error": error.to_string() }),
                    ),
                }
            }
        } else {
            *held = None;
            if let Err(error) = InstallId::forget(&self.data) {
                (self.journal)(
                    Level::Warn,
                    "the install id could not be deleted",
                    json!({ "error": error.to_string() }),
                );
            }
        }
    }

    fn wake(&self) {
        lock(&self.signal).woken = true;
        self.wake.notify_all();
    }

    fn stopping(&self) -> bool {
        lock(&self.signal).stop
    }

    /// The uploader thread: write what is queued, send what may be sent, then sleep until the
    /// next item or batch is due or something wakes it.
    fn run(&self) {
        let mut backoff = Backoff::default();
        loop {
            let pass = {
                let mut signal = lock(&self.signal);
                if signal.stop {
                    return;
                }
                signal.woken = false;
                signal.requested
            };
            self.write_pending(false);
            self.send_all(&mut backoff);
            let deadline = self.next_deadline(&backoff);
            let mut signal = lock(&self.signal);
            signal.completed = pass;
            self.wake.notify_all();
            while !signal.woken && !signal.stop {
                signal = match deadline {
                    Some(at) if self.clock.now() >= at => break,
                    Some(at) => {
                        let wait = self.clock.real_wait(at);
                        self.wake
                            .wait_timeout(signal, wait)
                            .unwrap_or_else(PoisonError::into_inner)
                            .0
                    }
                    None => self
                        .wake
                        .wait(signal)
                        .unwrap_or_else(PoisonError::into_inner),
                };
            }
        }
    }

    /// The earliest of the batch's deadline and the kinds' next attempts.
    fn next_deadline(&self, backoff: &Backoff) -> Option<Duration> {
        let batch = lock(&self.pending)
            .batch_started
            .map(|t| t + BATCH_INTERVAL);
        backoff.due.iter().flatten().copied().chain(batch).min()
    }

    /// Writes queued items to the spool, and the analytics batch when it is full, old enough, or
    /// `force` says so.
    fn write_pending(&self, force: bool) {
        let now = self.clock.now();
        let (items, batch, bug_folders, stalls) = {
            let mut pending = lock(&self.pending);
            let items = std::mem::take(&mut pending.items);
            let bug_folders = std::mem::take(&mut pending.bug_folders);
            let due = pending
                .batch_started
                .is_some_and(|t| now >= t + BATCH_INTERVAL);
            let batch = if force || due || pending.batch.len() >= BATCH_EVENTS {
                pending.batch_started = None;
                std::mem::take(&mut pending.batch)
            } else {
                Vec::new()
            };
            let stalls = std::mem::take(&mut pending.stalls);
            (items, batch, bug_folders, stalls)
        };
        let consent = self.consent.get();
        for (kind, headers, body) in items {
            if consent.may_write(kind) {
                self.write(kind, &headers, &body);
            }
        }
        for stall in &stalls {
            self.write_stall(stall);
        }
        if !bug_folders.is_empty() {
            for (folder, commit, archiver) in bug_folders {
                bugs::queue_reports_inner(self, &folder, &commit, &self.scrubber, archiver, true);
            }
        }
        if !batch.is_empty() && consent.may_write(Kind::Analytics) {
            let body = Value::Array(batch).to_string();
            self.write(Kind::Analytics, &Headers::new(), body.as_bytes());
        }
    }

    fn write(&self, kind: Kind, headers: &Headers, body: &[u8]) {
        if let Err(error) = self.spool.write(kind, self.clock.unix_ms(), headers, body) {
            (self.journal)(
                Level::Warn,
                "an item could not be written to the spool, so it was dropped",
                json!({ "kind": kind.name(), "error": error.to_string() }),
            );
        }
    }

    /// One pass over the spool: sends every item that consent and its kind's wait allow, oldest
    /// first within a kind and crash reports first.
    fn send_all(&self, backoff: &mut Backoff) {
        // A wait that has run out is over, whether or not its kind still has items.
        let now = self.clock.now();
        for due in &mut backoff.due {
            if due.is_some_and(|due| now >= due) {
                *due = None;
            }
        }
        let mut blocked = [false; 5];
        for entry in self.spool.entries() {
            let kind = entry.kind;
            let k = kind.index();
            let consent = self.consent.get();
            let now = self.clock.now();
            if blocked[k] {
                continue;
            }
            if !consent.may_send(kind) {
                if !consent.may_write(kind) {
                    self.spool.remove(&entry.path);
                }
                continue;
            }
            if backoff.due[k].is_some_and(|due| now < due) {
                blocked[k] = true;
                continue;
            }
            if self.stopping() {
                return;
            }
            let Some(item) = self.spool.read(&entry) else {
                continue;
            };
            lock(&self.signal).status.attempts += 1;
            let outcome = self.senders.get(kind).send(&item, &self.urls);
            match outcome {
                Outcome::Sent | Outcome::Accepted { .. } => {
                    if let Outcome::Accepted { id } = outcome {
                        self.keep_receipt(&item, id);
                    }
                    self.spool.remove(&item.path);
                    backoff.delay[k] = None;
                    backoff.due[k] = None;
                    lock(&self.signal).status.waits[k] = None;
                }
                Outcome::Retry { after } => {
                    let delay = backoff.delay[k].map_or(FIRST_DELAY, |d| (d * 2).min(MAX_DELAY));
                    backoff.delay[k] = Some(delay);
                    let wait = after.map_or(delay, |a| a.min(MAX_DELAY));
                    backoff.due[k] = Some(now + wait);
                    lock(&self.signal).status.waits[k] = Some(wait);
                    blocked[k] = true;
                    (self.journal)(
                        Level::Debug,
                        "a send failed and will be tried again",
                        json!({ "kind": kind.name(), "wait_s": wait.as_secs() }),
                    );
                }
                Outcome::Rejected { status } => {
                    if kind == Kind::Bundle {
                        self.keep_rejected_receipt(&item, status);
                    }
                    self.spool.remove(&item.path);
                    (self.journal)(
                        Level::Warn,
                        "the destination refused an item, so it was dropped",
                        json!({ "kind": kind.name(), "status": status }),
                    );
                }
                Outcome::Invalid(why) => {
                    self.spool.remove(&item.path);
                    (self.journal)(
                        Level::Warn,
                        "an item could not be sent as it is, so it was dropped",
                        json!({ "kind": kind.name(), "why": why }),
                    );
                }
                Outcome::Hold => blocked[k] = true,
            }
        }
    }

    fn keep_receipt(&self, item: &Item, id: String) {
        let (name, report) = receipt_name(item);
        let receipt = Receipt {
            status: ReceiptStatus::Accepted,
            accepted_unix_ms: self.clock.unix_ms(),
            id,
            code: None,
            report,
        };
        if let Err(error) = receipt::save(&self.data, &name, &receipt) {
            (self.journal)(
                Level::Warn,
                "a bug report was sent but its receipt could not be kept",
                json!({ "error": error.to_string() }),
            );
        }
        self.receipts_kept.fetch_add(1, Ordering::Release);
    }

    fn keep_rejected_receipt(&self, item: &Item, status: u16) {
        let (name, report) = receipt_name(item);
        let receipt = Receipt {
            status: ReceiptStatus::Rejected,
            accepted_unix_ms: self.clock.unix_ms(),
            id: String::new(),
            code: Some(status),
            report,
        };
        if let Err(error) = receipt::save(&self.data, &name, &receipt) {
            (self.journal)(
                Level::Warn,
                "a bug report was rejected but its receipt could not be kept",
                json!({ "error": error.to_string() }),
            );
        }
        self.receipts_kept.fetch_add(1, Ordering::Release);
    }
}

fn receipt_name(item: &Item) -> (String, Option<String>) {
    let report = item.headers.get("report").cloned();
    let name = report
        .clone()
        .filter(|r| {
            !r.is_empty()
                && r.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .unwrap_or_else(|| {
            item.path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("bundle")
                .to_owned()
        });
    (name, report)
}
