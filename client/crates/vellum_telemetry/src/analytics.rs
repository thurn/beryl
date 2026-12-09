//! Captures analytics with their original measurements and releases the first launch and
//! game's events into the ordinary batch only after consent.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::{
    BATCH_EVENTS, Consent, Event, FIRST_HOUR_TENTHS, Inner, InstallId, Kind, Pending, Telemetry,
    clock, lock,
};

pub(super) struct RecordedEvent {
    name: &'static str,
    unix_ms: u64,
    properties: Map<String, Value>,
}

impl Pending {
    fn push_event(&mut self, event: Value, now: Duration) -> bool {
        if self.batch.is_empty() {
            self.batch_started = Some(now);
        }
        self.batch.push(event);
        self.batch.len() == 1 || self.batch.len() >= BATCH_EVENTS
    }

    pub(super) fn apply_analytics_consent(&mut self, inner: &Inner, consent: Consent) {
        if !consent.may_write(Kind::Analytics) {
            self.batch.clear();
            self.batch_started = None;
        }
        if !consent.asked {
            return;
        }
        let held = std::mem::take(&mut self.before_answer);
        if !consent.gameplay_logs || held.is_empty() {
            return;
        }
        let Some(id) = lock(&inner.install_id).clone() else {
            return;
        };
        let facts = lock(&inner.facts).properties();
        let now = inner.clock.now();
        for mut event in held {
            // The host supplies some facts after opening, such as the surface size.
            // Keep the values already known when the event was captured.
            for (key, value) in &facts {
                event
                    .properties
                    .entry(key.clone())
                    .or_insert_with(|| value.clone());
            }
            self.push_event(event.json(&id, &inner.scrubber), now);
        }
    }
}

impl Telemetry {
    /// Records an event with the time and common properties at capture. While the Analytics
    /// prompt is unanswered, only the bounded startup and first-game measurements are kept,
    /// in memory. After an answer, gameplay logs and an install id are required. The first-hour
    /// rule applies at capture.
    pub fn record(&self, event: &Event) {
        let inner = &*self.inner;
        if !inner.urls.analytics_on()
            || (!event.always_sent() && self.match_tenths() >= FIRST_HOUR_TENTHS)
        {
            return;
        }
        let mut pending = lock(&inner.pending);
        let consent = inner.consent.get();
        if !consent.asked {
            if event.held_limit()
                > pending
                    .before_answer
                    .iter()
                    .filter(|e| e.name == event.name())
                    .count()
            {
                pending.before_answer.push(inner.capture(event));
            }
            return;
        }
        if consent.gameplay_logs
            && let Some(id) = self.install_id()
        {
            let wake = pending.push_event(
                inner.capture(event).json(&id, &inner.scrubber),
                inner.clock.now(),
            );
            drop(pending);
            if wake {
                inner.wake();
            }
        }
    }

    /// Queues one `PostHog` event, a JSON object with `event`, `distinct_id` and `properties`.
    /// Events are written as one item every 30 seconds, at 50 events, or at a flush. Nothing
    /// happens while gameplay logs are off or analytics has no destination.
    pub fn record_analytics(&self, event: Value) {
        let inner = &*self.inner;
        let wake = {
            let mut pending = lock(&inner.pending);
            if !inner.may_spool(Kind::Analytics) {
                return;
            }
            pending.push_event(event, inner.clock.now())
        };
        if wake {
            inner.wake();
        }
    }
}

impl RecordedEvent {
    fn json(mut self, id: &InstallId, scrubber: &vellum_shell::Scrubber) -> Value {
        for key in ["game", "cpu_brand", "adapter_name"] {
            if let Some(Value::String(text)) = self.properties.get_mut(key) {
                *text = scrubber.scrub(text);
            }
        }
        self.properties.insert("$ip".to_owned(), Value::Null);
        self.properties
            .insert("$geoip_disable".to_owned(), Value::Bool(true));
        json!({
            "event": self.name,
            "timestamp": clock::timestamp(self.unix_ms),
            "distinct_id": id.as_str(),
            "properties": self.properties,
        })
    }
}

impl Inner {
    fn capture(&self, event: &Event) -> RecordedEvent {
        let unix_ms = self.clock.unix_ms();
        let mut properties = lock(&self.facts).properties();
        properties.extend(event.properties());
        RecordedEvent {
            name: event.name(),
            unix_ms,
            properties,
        }
    }
}
