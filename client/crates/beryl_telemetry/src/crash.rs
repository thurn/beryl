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
//! module names) is scrubbed with the message and the frames.
//!
//! At most [`MAX_CRASHES_PER_DAY`] crash items are written on one day (UTC), so that a version
//! that crashes at every start cannot use up the month's allowance. Further ones are dropped and
//! journaled.

use std::sync::Arc;
use std::time::Duration;

use sentry::protocol::Thread;
use sentry::{Client, ClientOptions, Envelope, Hub, Transport};
use serde_json::{Map, Value, json};

use crate::constants::MAX_CRASHES_PER_DAY;
use crate::facts::Facts;
use crate::journal::Level;
use crate::spool::{Headers, Kind};
use crate::state::{State, day};
use crate::{Inner, Telemetry, destination_on, lock};

/// Passes a whole serialised event through the app's scrubber (`beryl_shell::Scrubber`), which
/// this crate cannot link.
pub type Scrub = Arc<dyn Fn(&mut Value) + Send + Sync>;

/// The journal's latest records, as a JSON array, from the app's journal
/// (`beryl_session::journal::recent`).
pub type Recent = Arc<dyn Fn() -> Value + Send + Sync>;

/// How many of the journal's latest records a crash event carries.
pub const JOURNAL_RECORDS: usize = 50;

/// What crash events carry besides the panic, and how they are scrubbed.
pub struct CrashReports {
    /// The build's commit, which is the event's `release` and its `commit` tag.
    pub commit: String,
    /// The update channel, which is the event's `environment`.
    pub channel: String,
    /// The common properties every event carries as tags.
    pub facts: Facts,
    pub scrub: Scrub,
    /// The journal's latest [`JOURNAL_RECORDS`] records.
    pub recent: Recent,
}

/// The installed crash reporter. Dropping it stops reporting; the panic hook stays installed
/// and does nothing until another reporter starts.
pub struct Reporter {
    client: Arc<Client>,
}

impl Drop for Reporter {
    fn drop(&mut self) {
        self.client.close(None);
    }
}

impl Telemetry {
    /// Starts reporting panics into this telemetry's spool, and gives the reporter to hold for as
    /// long as panics are to be reported. The first reporter of a process installs a panic hook
    /// that runs before the hooks installed earlier, then calls them, so the app installs the
    /// journal's hook first. `None` when crash reports have no destination.
    #[must_use]
    pub fn report_crashes(&self, reports: CrashReports) -> Option<Reporter> {
        if !destination_on(&self.inner.urls, Kind::Envelope) {
            return None;
        }
        let transport = Arc::new(SpoolTransport {
            inner: Arc::clone(&self.inner),
            commit: reports.commit.clone(),
            tags: reports.facts.properties(),
            scrub: reports.scrub,
            recent: reports.recent,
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
        options.transport = Some(Arc::new(transport));
        // Not `sentry::init`, which binds the client only to the calling thread's hub when that
        // thread is not the one that first used Sentry. Every thread whose hub is made after this
        // (any thread on its first panic) copies the main hub's client.
        let client = Arc::new(Client::from(sentry::apply_defaults(options)));
        for hub in [Hub::main(), Hub::current()] {
            hub.bind_client(Some(Arc::clone(&client)));
            hub.configure_scope(|scope| scope.set_user(None));
        }
        client.is_enabled().then_some(Reporter { client })
    }
}

/// Writes each event to the spool instead of sending it.
struct SpoolTransport {
    inner: Arc<Inner>,
    commit: String,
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
        let Ok(Value::Object(mut event)) = serde_json::to_value(event) else {
            (self.inner.journal)(
                Level::Warn,
                "a crash event could not be serialised, so it was dropped",
                Value::Null,
            );
            return;
        };
        self.add_context(&mut event);
        let mut event = Value::Object(event);
        // The last step: everything the event carries, whoever filled it in.
        (self.scrub)(&mut event);
        self.inner
            .spool_crash(Kind::Envelope, &Headers::new(), &envelope_bytes(&event));
    }

    fn flush(&self, _: Duration) -> bool {
        // Every envelope is on disk by the time `send_envelope` returns.
        true
    }
}

impl SpoolTransport {
    /// Adds the tags and the journal's records, and removes the fields that could name the
    /// machine or the player.
    fn add_context(&self, event: &mut Map<String, Value>) {
        event.remove("server_name");
        event.remove("user");
        let tags = event
            .entry("tags")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(tags) = tags {
            for (key, value) in &self.tags {
                let text = match value {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                tags.insert(key.clone(), Value::String(text));
            }
            tags.insert("commit".to_owned(), Value::String(self.commit.clone()));
            if let Some(id) = lock(&self.inner.install_id).as_ref() {
                tags.insert("install".to_owned(), Value::String(id.as_str().to_owned()));
            }
        }
        let extra = event
            .entry("extra")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(extra) = extra {
            extra.insert("journal".to_owned(), (self.recent)());
        }
    }
}

/// An envelope of one event item: the envelope's header, the item's header and the event.
fn envelope_bytes(event: &Value) -> Vec<u8> {
    let payload = event.to_string();
    let header = json!({ "event_id": event.get("event_id") });
    let item = json!({ "type": "event", "length": payload.len() });
    format!("{header}\n{item}\n{payload}\n").into_bytes()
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
