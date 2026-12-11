//! Crash reports for Rust panics: the `sentry` crate builds an event from each panic, with its
//! backtrace and the operating system's contexts, and a transport of this crate's own writes it
//! to the spool as an [`Kind::Envelope`] item instead of sending it. The uploader sends it later,
//! like every other item, so a panic is reported when the machine is offline, when the app exits
//! straight after it, and before the player has answered the Analytics prompt (the item is held
//! until the answer, and a "No" deletes it).
//!
//! The transport adds to each event the install id (when one exists), the common properties of
//! [`Facts`] and the build's commit as tags, and the journal's latest records as `extra`. It
//! removes `server_name` and `user`, and its last step passes the whole serialised event through
//! the app's scrubber, so that what the `sentry` crate fills in by itself (contexts, image paths,
//! module names) is scrubbed with the message and the frames. Only the paths of the event's debug
//! images are scrubbed, never their identifiers ([`scrub_images`]).
//!
//! The `sentry` crate's debug images integration lists every loaded binary in the event's
//! `debug_meta`, with its load address, size and debug id. Sentry needs that list to match each
//! frame's address to the debug file the publish uploaded for that binary; without it every
//! frame is an `unknown_image` and every panic looks alike.
//!
//! At most [`MAX_CRASHES_PER_DAY`] crash items are written on one day (UTC), so that a version
//! that crashes at every start cannot use up the month's allowance. Further ones are dropped and
//! journaled.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Once, TryLockError, Weak};
use std::time::{Duration, SystemTime};

use sentry::protocol::{Attachment, EnvelopeItem, Event, Thread};
use sentry::{Client, ClientOptions, Envelope, Hub, Transport};
use serde_json::{Map, Value, json};

use crate::constants::MAX_CRASHES_PER_DAY;
use crate::facts::Facts;
use crate::journal::Level;
use crate::replay::gzip;
use crate::spool::{Headers, Kind};
use crate::state::{State, day};
use crate::{Inner, Telemetry, destination_on, lock};

/// Passes a whole serialised event through the app's scrubber (`vellum_shell::Scrubber`), which
/// this crate cannot link.
pub type Scrub = Arc<dyn Fn(&mut Value) + Send + Sync>;

/// The journal's latest records, as a JSON array, from the app's journal
/// (`vellum_session::journal::recent_nowait`).
pub type Recent = Arc<dyn Fn() -> Value + Send + Sync>;

/// How many of the journal's latest records a crash event carries in `extra.journal`.
pub const JOURNAL_RECORDS: usize = 50;

/// How many of the journal's latest records a crash report attaches in `journal.jsonl.gz`.
pub const JOURNAL_ATTACHMENT_RECORDS: usize = 2000;

/// How much of the frame log tail a crash report attaches, in milliseconds (two minutes).
const FRAME_LOG_TAIL_MS: f64 = 120_000.0;

/// What the panic hook needs to gather scrubbed attachments without blocking on other threads.
pub(crate) struct AttachmentContext {
    pub(crate) inner: Arc<Inner>,
    scrub: Scrub,
    recent: Recent,
}

/// The active crash reporter's attachment context, read with `try_lock` inside the panic hook.
static ACTIVE: Mutex<Option<Weak<AttachmentContext>>> = Mutex::new(None);
/// Ensures our attachment panic hook is installed at most once, after Sentry's hook.
static HOOK_INSTALLED: Once = Once::new();

thread_local! {
    /// Set on the short-lived helper thread that gathers attachments, so a panic inside
    /// attachment gathering unwinds into `catch_unwind` without invoking Sentry's hook.
    static IN_HELPER: Cell<bool> = const { Cell::new(false) };
    /// True on the panicking thread while our panic hook is running `previous(info)`.
    static IN_PANIC_HOOK: Cell<bool> = const { Cell::new(false) };
    /// The journal records already gathered on the helper thread for this panic, so
    /// `SpoolTransport::add_context` reuses them instead of calling `recent` again on the
    /// panicking thread.
    static PENDING_JOURNAL: RefCell<Option<Value>> = const { RefCell::new(None) };
}

/// Panics on purpose for the crash check, with the event tagged `vellum.check=<run>` so that
/// the check can find it in Sentry and the intake can skip it. The message names the run, so
/// that each run is an issue of its own, which the check resolves once the event has arrived.
/// Never inlined, so that the check can find this function among the event's symbolicated frames.
#[inline(never)]
pub fn panic_for_check(run: &str) -> ! {
    Hub::current().configure_scope(|scope| scope.set_tag("vellum.check", run));
    panic!("vellum crash check {run}");
}

/// What crash events carry besides the panic, and how they are scrubbed.
pub struct CrashReports {
    /// The build's commit, which is the event's `release` and its `commit` tag.
    pub commit: String,
    /// The update channel, which is the event's `environment`.
    pub channel: String,
    /// The common properties every event carries as tags.
    pub facts: Facts,
    pub scrub: Scrub,
    /// The journal's latest [`JOURNAL_ATTACHMENT_RECORDS`] records.
    pub recent: Recent,
}

/// The installed crash reporter. Dropping it stops reporting; the panic hook stays installed
/// and does nothing until another reporter starts.
pub struct Reporter {
    pub(crate) client: Arc<Client>,
    /// Kept alive so the panic hook can upgrade [`ACTIVE`] while this reporter lives.
    pub(crate) attachments: Arc<AttachmentContext>,
    /// Writes events that the app builds itself, such as a freeze ([`crate::hang`]).
    pub(crate) transport: Arc<SpoolTransport>,
}

impl Drop for Reporter {
    fn drop(&mut self) {
        if let Ok(mut active) = ACTIVE.try_lock()
            && active
                .as_ref()
                .and_then(Weak::upgrade)
                .is_some_and(|current| Arc::ptr_eq(&current, &self.attachments))
        {
            *active = None;
        }
        self.client.close(None);
    }
}

impl Telemetry {
    /// Queues a Sentry message about a stalled game while crash reporting is allowed.
    /// The uploader prepares the replay attachment using the path captured at game over.
    pub fn report_stall(&self, code: u8) {
        self.report_warning(
            "Vellum game stalled",
            [("stall_code".to_owned(), code.to_string())].into(),
        );
    }

    /// Queues a Sentry warning with `message` and `tags` and the current game's replay while
    /// crash reporting is allowed. The uploader prepares the replay attachment using the path
    /// the app last gave to `set_replay`. Every warning obeys the player's consent the way a
    /// panic report does, and none uses the daily crash allowance.
    pub fn report_warning(&self, message: &'static str, tags: BTreeMap<String, String>) {
        let inner = &self.inner;
        if !destination_on(&inner.urls, Kind::Envelope) {
            return;
        }
        let mut pending = lock(&inner.pending);
        if !inner.consent.get().may_send(Kind::Envelope) {
            return;
        }
        pending.stalls.push(WarningReport {
            message,
            tags,
            replay: lock(&inner.replay).clone(),
            at: SystemTime::now(),
        });
        drop(pending);
        inner.wake();
    }

    /// Starts reporting panics into this telemetry's spool, and gives the reporter to hold for as
    /// long as panics are to be reported. The first reporter of a process installs a panic hook
    /// that runs before the hooks installed earlier, then calls them, so the app installs the
    /// journal's hook first. `None` when crash reports have no destination.
    #[must_use]
    pub fn report_crashes(&self, reports: CrashReports) -> Option<Reporter> {
        if !destination_on(&self.inner.urls, Kind::Envelope) {
            return None;
        }
        let mut tags = reports.facts.properties();
        tags.insert("commit".to_owned(), Value::String(reports.commit.clone()));
        let transport = Arc::new(SpoolTransport {
            inner: Arc::clone(&self.inner),
            tags,
            scrub: Arc::clone(&reports.scrub),
            recent: Arc::clone(&reports.recent),
        });
        // `ClientOptions` cannot be built with a struct expression: its fields are set one by one.
        let mut options = ClientOptions::new();
        options.dsn = self.inner.urls.sentry_dsn.parse().ok();
        options.release = Some(reports.commit.into());
        options.environment = Some(reports.channel.into());
        options.send_default_pii = false;
        options.attach_stacktrace = true;
        // `sentry::init` fills in the host name when this is `None`; the transport removes it.
        options.server_name = None;
        // Sessions would be envelopes with no event: release health is not reported.
        options.auto_session_tracking = false;
        options.before_send = Some(Arc::new(|mut event| {
            // The thread that panicked, by name, which the panic integration leaves out.
            // `before_send` runs on the thread that captures the event.
            let current = std::thread::current();
            event.threads = vec![Thread {
                name: current.name().map(str::to_owned),
                crashed: true,
                current: true,
                ..Thread::default()
            }]
            .into();
            Some(event)
        }));
        options.transport = Some(Arc::new(Arc::clone(&transport)));
        // Not `sentry::init`, which binds the client only to the calling thread's hub when that
        // thread is not the one that first used Sentry. Every thread whose hub is made after this
        // (any thread on its first panic) copies the main hub's client.
        let client = Arc::new(Client::from(sentry::apply_defaults(options)));
        for hub in [Hub::main(), Hub::current()] {
            hub.bind_client(Some(Arc::clone(&client)));
            hub.configure_scope(|scope| scope.set_user(None));
        }
        if !client.is_enabled() {
            return None;
        }
        let attachments = Arc::new(AttachmentContext {
            inner: Arc::clone(&self.inner),
            scrub: reports.scrub,
            recent: reports.recent,
        });
        *lock(&ACTIVE) = Some(Arc::downgrade(&attachments));
        // Installed after Sentry's panic hook so ours runs first, adds the scrubbed attachments
        // to the scope, and then calls Sentry's hook.
        install_attachment_hook();
        Some(Reporter {
            client,
            attachments,
            transport,
        })
    }
}

pub(super) struct WarningReport {
    message: &'static str,
    tags: BTreeMap<String, String>,
    replay: Option<PathBuf>,
    at: SystemTime,
}

impl Inner {
    /// Writes a warning with the game's replay through the same spool as Sentry panics.
    pub(super) fn write_warning(&self, report: &WarningReport) {
        if !self.consent.get().may_send(Kind::Envelope) {
            return;
        }
        let facts = lock(&self.facts).clone();
        let event = Event {
            message: Some(report.message.to_owned()),
            level: sentry::Level::Warning,
            release: facts.commit.clone().map(Into::into),
            environment: facts.channel.clone().map(Into::into),
            timestamp: report.at,
            tags: report.tags.clone(),
            ..Event::default()
        };
        let Ok(Value::Object(mut event)) = serde_json::to_value(event) else {
            return;
        };
        add_tags(self, &mut event, &facts.properties());
        let mut event = Value::Object(event);
        self.scrubber.scrub_json(&mut event);
        let attachment = report
            .replay
            .as_deref()
            .and_then(|path| replay_attachment(path, &|value| self.scrubber.scrub_json(value)));
        let attachments = attachment.as_ref();
        if self.consent.get().may_send(Kind::Envelope) {
            self.write(
                Kind::Envelope,
                &Headers::new(),
                &envelope_bytes(&event, attachments.as_slice()),
            );
        }
    }
}

/// Writes each event to the spool instead of sending it.
pub(crate) struct SpoolTransport {
    inner: Arc<Inner>,
    /// The common properties.
    tags: Map<String, Value>,
    scrub: Scrub,
    recent: Recent,
}

impl Transport for SpoolTransport {
    fn send_envelope(&self, envelope: Envelope) {
        // An envelope with no event (a session update, a client report) is not a crash report.
        let Some(event) = envelope.event() else {
            return;
        };
        let Ok(Value::Object(event)) = serde_json::to_value(event) else {
            (self.inner.journal)(
                Level::Warn,
                "a crash event could not be serialised, so it was dropped",
                Value::Null,
            );
            return;
        };
        let attachments: Vec<&Attachment> = envelope
            .items()
            .filter_map(|item| match item {
                EnvelopeItem::Attachment(attachment) => Some(attachment),
                _ => None,
            })
            .collect();
        self.write_event(event, &attachments);
    }

    fn flush(&self, _: Duration) -> bool {
        // Every envelope is on disk by the time `send_envelope` returns.
        true
    }
}

impl SpoolTransport {
    /// Adds the context every crash event carries, scrubs the whole event and writes it with
    /// `attachments` to the spool, under the daily limit. Says whether it was written.
    pub(crate) fn write_event(
        &self,
        mut event: Map<String, Value>,
        attachments: &[&Attachment],
    ) -> bool {
        self.add_context(&mut event);
        let debug_meta = event.remove("debug_meta");
        let mut event = Value::Object(event);
        // The last step: everything the event carries, whoever filled it in.
        (self.scrub)(&mut event);
        if let (Some(meta), Value::Object(event)) = (debug_meta, &mut event) {
            event.insert("debug_meta".to_owned(), scrub_images(meta, &*self.scrub));
        }
        self.inner.spool_crash(
            Kind::Envelope,
            &Headers::new(),
            &envelope_bytes(&event, attachments),
        )
    }

    /// Adds the tags and the journal's records, and removes the fields that could name the
    /// machine or the player.
    fn add_context(&self, event: &mut Map<String, Value>) {
        event.remove("server_name");
        event.remove("user");
        add_tags(&self.inner, event, &self.tags);
        let extra = event
            .entry("extra")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(extra) = extra {
            let raw = PENDING_JOURNAL
                .with(|slot| slot.borrow_mut().take())
                .unwrap_or_else(|| {
                    if IN_PANIC_HOOK.with(Cell::get) {
                        Value::Array(Vec::new())
                    } else {
                        (self.recent)()
                    }
                });
            let journal = match raw {
                Value::Array(records) => {
                    let start = records.len().saturating_sub(JOURNAL_RECORDS);
                    Value::Array(records.into_iter().skip(start).collect())
                }
                other => other,
            };
            extra.insert("journal".to_owned(), journal);
        }
    }
}

/// The fields of a debug image that hold a path, which can name the home folder or the user.
const IMAGE_PATHS: [&str; 3] = ["code_file", "debug_file", "name"];

/// `debug_meta` with only the paths of its images scrubbed. Its debug ids, code ids and
/// addresses are what Sentry matches an uploaded debug file by, and are hexadecimal, so the
/// scrubber must not see them: a user or host name such as `cafe` or `beef` would replace a
/// group of a debug id that happens to spell it, and the frames would no longer symbolicate.
fn scrub_images(mut meta: Value, scrub: &dyn Fn(&mut Value)) -> Value {
    if let Some(images) = meta.get_mut("images").and_then(Value::as_array_mut) {
        for image in images.iter_mut().filter_map(Value::as_object_mut) {
            for key in IMAGE_PATHS {
                if let Some(path) = image.get_mut(key) {
                    scrub(path);
                }
            }
        }
    }
    meta
}

fn add_tags(inner: &Inner, event: &mut Map<String, Value>, properties: &Map<String, Value>) {
    let tags = event
        .entry("tags")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(tags) = tags {
        for (key, value) in properties {
            let text = match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            tags.insert(key.clone(), Value::String(text));
        }
        if let Some(id) = lock(&inner.install_id).as_ref() {
            tags.insert("install".to_owned(), Value::String(id.as_str().to_owned()));
        }
    }
}

/// An envelope of one event item followed by any attachment items.
fn envelope_bytes(event: &Value, attachments: &[&Attachment]) -> Vec<u8> {
    let payload = event.to_string();
    let header = json!({ "event_id": event.get("event_id") });
    let item = json!({ "type": "event", "length": payload.len() });
    let mut bytes = format!("{header}\n{item}\n{payload}\n").into_bytes();
    for attachment in attachments {
        if attachment.to_writer(&mut bytes).is_ok() {
            bytes.push(b'\n');
        }
    }
    bytes
}

/// What the helper thread gathered for one panic: the scrubbed attachments and the raw journal
/// records for `extra.journal`.
pub(crate) struct Gathered {
    pub(crate) attachments: Vec<Attachment>,
    pub(crate) journal: Option<Value>,
}

/// Installs our panic hook once, wrapping Sentry's hook so ours adds the scrubbed attachments
/// before Sentry captures the panic.
fn install_attachment_hook() {
    HOOK_INSTALLED.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if IN_HELPER.with(Cell::get) {
                // A panic inside our own attachment gathering runs on a helper thread with its
                // own panic count of 0, so returning here lets `catch_unwind` catch it cleanly
                // without aborting the process or reporting a second crash.
                return;
            }
            // Gathering runs on a fresh helper thread: Rust aborts on any second panic on the
            // panicking thread itself (even inside `catch_unwind`), whereas a panic on the helper
            // thread unwinds cleanly and never hides the original panic.
            let gathered = std::thread::Builder::new()
                .name("crash-attach".to_owned())
                .spawn(|| {
                    IN_HELPER.with(|flag| flag.set(true));
                    gather_attachments()
                })
                .ok()
                .and_then(|handle| handle.join().ok())
                .unwrap_or(Gathered {
                    attachments: Vec::new(),
                    journal: None,
                });
            let attached = !gathered.attachments.is_empty();
            if attached {
                Hub::current().configure_scope(|scope| {
                    for attachment in gathered.attachments {
                        scope.add_attachment(attachment);
                    }
                });
            }
            PENDING_JOURNAL.with(|slot| *slot.borrow_mut() = gathered.journal);
            IN_PANIC_HOOK.with(|flag| flag.set(true));
            previous(info);
            IN_PANIC_HOOK.with(|flag| flag.set(false));
            PENDING_JOURNAL.with(|slot| *slot.borrow_mut() = None);
            if attached {
                Hub::current().configure_scope(sentry::Scope::clear_attachments);
            }
        }));
    });
}

fn try_lock_nowait<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Gathers the scrubbed, gzipped replay, journal and frame log tail attachments without blocking
/// on any lock another thread may hold. A panic in one attachment does not prevent the others.
fn gather_attachments() -> Gathered {
    match try_lock_nowait(&ACTIVE).and_then(|guard| guard.as_ref().and_then(Weak::upgrade)) {
        Some(ctx) => gather_from(&ctx),
        None => Gathered {
            attachments: Vec::new(),
            journal: None,
        },
    }
}

/// [`gather_attachments`] for the reporter `ctx`: also what a freeze report attaches, gathered
/// on the watchdog's thread while the frozen thread may hold any lock.
pub(crate) fn gather_from(ctx: &AttachmentContext) -> Gathered {
    let empty = Gathered {
        attachments: Vec::new(),
        journal: None,
    };
    if !ctx.inner.consent.get().may_write(Kind::Envelope) {
        return empty;
    }
    let mut attachments = Vec::new();
    if let Ok(Some(attachment)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let path = try_lock_nowait(&ctx.inner.replay).and_then(|g| g.clone())?;
        replay_attachment(&path, &*ctx.scrub)
    })) {
        attachments.push(attachment);
    }
    let journal = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let raw = (ctx.recent)();
        let attachment = journal_attachment_from(&raw, &ctx.scrub);
        (raw, attachment)
    })) {
        Ok((raw, attachment)) => {
            if let Some(attachment) = attachment {
                attachments.push(attachment);
            }
            Some(raw)
        }
        Err(_) => None,
    };
    if let Ok(Some(attachment)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let path = try_lock_nowait(&ctx.inner.frame_log).and_then(|g| g.clone())?;
        frame_log_attachment(&path, &ctx.scrub)
    })) {
        attachments.push(attachment);
    }
    Gathered {
        attachments,
        journal,
    }
}

fn scrub_text(text: &str, scrub: &dyn Fn(&mut Value)) -> String {
    let mut value = Value::String(text.to_owned());
    scrub(&mut value);
    match value {
        Value::String(scrubbed) => scrubbed,
        other => other.to_string(),
    }
}

fn gzip_attachment(filename: &str, bytes: &[u8]) -> Option<Attachment> {
    let buffer = gzip(bytes).ok()?;
    Some(Attachment {
        buffer,
        filename: filename.to_owned(),
        content_type: Some("application/gzip".to_owned()),
        ty: None,
    })
}

fn replay_attachment(path: &Path, scrub: &dyn Fn(&mut Value)) -> Option<Attachment> {
    let text = std::fs::read_to_string(path).ok()?;
    let scrubbed = match serde_json::from_str::<Value>(&text) {
        Ok(mut value) => {
            scrub(&mut value);
            serde_json::to_string(&value).ok()?
        }
        Err(_) => scrub_text(&text, scrub),
    };
    gzip_attachment("replay.json.gz", scrubbed.as_bytes())
}

fn journal_attachment_from(raw: &Value, scrub: &Scrub) -> Option<Attachment> {
    let mut value = raw.clone();
    scrub(&mut value);
    let Value::Array(records) = value else {
        return None;
    };
    if records.is_empty() {
        return None;
    }
    let mut lines = String::new();
    for record in records {
        if let Ok(line) = serde_json::to_string(&record) {
            lines.push_str(&line);
            lines.push('\n');
        }
    }
    if lines.is_empty() {
        return None;
    }
    gzip_attachment("journal.jsonl.gz", lines.as_bytes())
}

fn frame_log_attachment(path: &Path, scrub: &Scrub) -> Option<Attachment> {
    let text = std::fs::read_to_string(path).ok()?;
    let tail = frame_log_tail(&text, FRAME_LOG_TAIL_MS, scrub);
    if tail.is_empty() {
        return None;
    }
    gzip_attachment("frames.jsonl.gz", tail.as_bytes())
}

/// Keeps the frame log's startup header lines (`run`, `tier`) and every line within `window_ms`
/// of the latest timestamp in the file, scrubbing every kept line.
fn frame_log_tail(text: &str, window_ms: f64, scrub: &Scrub) -> String {
    enum FrameLine<'a> {
        Json {
            value: Value,
            time_ms: Option<f64>,
            header: bool,
        },
        Raw(&'a str),
    }

    let mut parsed = Vec::new();
    let mut max_ms: Option<f64> = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(value) => {
                let time_ms = frame_line_time_ms(&value);
                if let Some(t) = time_ms {
                    max_ms = Some(max_ms.map_or(t, |m| m.max(t)));
                }
                let header = is_frame_header(&value);
                parsed.push(FrameLine::Json {
                    value,
                    time_ms,
                    header,
                });
            }
            Err(_) => parsed.push(FrameLine::Raw(line)),
        }
    }

    let cutoff = max_ms.map(|m| m - window_ms);
    let mut out = String::new();
    let mut after_cutoff = cutoff.is_none();
    for entry in parsed {
        match entry {
            FrameLine::Json {
                mut value,
                time_ms,
                header,
            } => {
                let keep = if header {
                    true
                } else if let Some(t) = time_ms {
                    let in_window = cutoff.is_none_or(|c| t >= c);
                    if in_window {
                        after_cutoff = true;
                    }
                    in_window
                } else {
                    after_cutoff
                };
                if keep {
                    scrub(&mut value);
                    if let Ok(line) = serde_json::to_string(&value) {
                        out.push_str(&line);
                        out.push('\n');
                    }
                }
            }
            FrameLine::Raw(line) => {
                if after_cutoff {
                    out.push_str(&scrub_text(line, &**scrub));
                    out.push('\n');
                }
            }
        }
    }
    out
}

fn is_frame_header(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|map| map.contains_key("run") || map.contains_key("tier"))
}

/// The timestamp of a frame log line in milliseconds since the run started, if it carries one.
fn frame_line_time_ms(value: &Value) -> Option<f64> {
    let map = value.as_object()?;
    if let Some(late) = map.get("late") {
        return late.get("at_ms").and_then(Value::as_f64);
    }
    if let Some(input) = map.get("input") {
        return input.get("at_ms").and_then(Value::as_f64);
    }
    if let Some(summary) = map.get("summary") {
        return summary
            .get("seconds")
            .and_then(Value::as_f64)
            .map(|s| s * 1000.0);
    }
    if let Some(ms) = map.get("first_shown_ms").and_then(Value::as_f64) {
        return Some(ms);
    }
    if let Some(ms) = map.get("lifecycle_shown_ms").and_then(Value::as_f64) {
        return Some(ms);
    }
    if let Some(window) = map.get("timing_window") {
        return window
            .get("end_ns")
            .and_then(Value::as_u64)
            .map(|ns| ns as f64 / 1e6);
    }
    if let Some(change) = map.get("pacing_change") {
        return change
            .get("at_ns")
            .and_then(Value::as_u64)
            .map(|ns| ns as f64 / 1e6);
    }
    None
}

impl Inner {
    /// Writes a crash item to the spool at once, since the process may end straight after a
    /// panic, and wakes the uploader. Nothing is written when consent forbids it, crash reports
    /// have no destination, or [`MAX_CRASHES_PER_DAY`] were written today already; the last is
    /// journaled. Says whether it was written.
    pub(crate) fn spool_crash(&self, kind: Kind, headers: &Headers, body: &[u8]) -> bool {
        if !self.consent.get().may_write(kind) || !destination_on(&self.urls, kind) {
            return false;
        }
        let today = day(self.clock.unix_ms());
        {
            let _counting = lock(&self.crash_count);
            let mut state = State::load(&self.data);
            state.crashes.retain(|day, _| *day == today);
            let count = state.crashes.entry(today.clone()).or_insert(0);
            if *count >= MAX_CRASHES_PER_DAY {
                (self.journal)(
                    Level::Warn,
                    "today's crash reports reached their limit, so one was dropped",
                    json!({ "kind": kind.name(), "day": today, "limit": MAX_CRASHES_PER_DAY }),
                );
                return false;
            }
            *count += 1;
            if let Err(error) = state.save(&self.data) {
                (self.journal)(
                    Level::Warn,
                    "today's count of crash reports could not be saved",
                    json!({ "error": error.to_string() }),
                );
            }
        }
        self.write(kind, headers, body);
        self.wake();
        true
    }
}
