//! How each kind of item is sent: the [`Sender`] trait, the table of one sender per kind, and
//! the senders for `PostHog`, Sentry and the intake Worker. Minidumps are sent by
//! [`crate::minidump`]'s sender.

use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::constants::{REQUEST_LIMITS, Urls, platform};
use crate::minidump::Minidump;
use crate::spool::{Item, Kind};

/// What became of one attempt to send an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The destination took it: delete it.
    Sent,
    /// The Worker took a bug report and named it `id`: delete it and keep a receipt.
    Accepted { id: String },
    /// A network error, a 408, a 425, a 429 or a 5xx: keep it and wait, `after` when the
    /// destination said how long, or else twice as long as last time.
    Retry { after: Option<Duration> },
    /// Any other answer: delete it and journal the status.
    Rejected { status: u16 },
    /// The item cannot be sent as it is: delete it and journal why.
    Invalid(String),
    /// Nothing can send this kind yet, or its destination is off: keep it and try again later.
    Hold,
}

/// Sends one kind of item.
pub trait Sender: Send + Sync {
    fn send(&self, item: &Item, urls: &Urls) -> Outcome;
}

/// One sender per kind.
pub struct Senders([Box<dyn Sender>; 5]);

impl Senders {
    /// The senders a build uses.
    #[must_use]
    pub fn standard() -> Self {
        Self::standard_within(REQUEST_LIMITS)
    }

    /// The senders a build uses, bounded by `limits`, which a test makes short.
    #[must_use]
    pub fn standard_within(limits: vellum_net::Limits) -> Self {
        let http = agent_within(limits);
        Self([
            Box::new(Analytics(http.clone())),
            Box::new(Envelope(http.clone())),
            Box::new(Minidump(http.clone())),
            Box::new(Replay(http.clone())),
            Box::new(Bundle(http)),
        ])
    }

    /// Replaces the sender for `kind`.
    #[must_use]
    pub fn set(mut self, kind: Kind, sender: Box<dyn Sender>) -> Self {
        self.0[kind.index()] = sender;
        self
    }

    pub(crate) fn get(&self, kind: Kind) -> &dyn Sender {
        &*self.0[kind.index()]
    }
}

/// The TLS the uploads use: the system's, except on Android (Cargo.toml).
#[cfg(not(target_os = "android"))]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::NativeTls;
#[cfg(target_os = "android")]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::Rustls;

/// The HTTP client every sender shares. Statuses come back as answers, not errors, so that a
/// sender can read `Retry-After`.
#[must_use]
pub fn agent() -> ureq::Agent {
    agent_within(REQUEST_LIMITS)
}

/// The same client bounded by `limits`, which a test makes short.
#[must_use]
pub fn agent_within(limits: vellum_net::Limits) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(format!("ProjectVellum/{}", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(limits.total))
        .timeout_connect(Some(limits.connect))
        .timeout_per_read(Some(limits.read))
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().provider(TLS).build())
        .build()
        .into()
}

/// The outcome of a request, from its answer or its error.
pub fn outcome(answer: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Outcome {
    let Ok(answer) = answer else {
        return Outcome::Retry { after: None };
    };
    let status = answer.status().as_u16();
    match status {
        200..=299 => Outcome::Sent,
        408 | 425 | 429 | 500..=599 => Outcome::Retry {
            after: answer
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse().ok())
                .map(Duration::from_secs),
        },
        _ => Outcome::Rejected { status },
    }
}

/// `POST {host}/batch/` with `{"api_key", "batch"}`. Every event is marked so that `PostHog`
/// stores no IP address and looks up no location.
struct Analytics(ureq::Agent);

impl Sender for Analytics {
    fn send(&self, item: &Item, urls: &Urls) -> Outcome {
        if !urls.analytics_on() {
            return Outcome::Hold;
        }
        let Ok(Value::Array(mut events)) = serde_json::from_slice::<Value>(&item.body) else {
            return Outcome::Invalid("the batch is not a JSON array".to_owned());
        };
        for event in &mut events {
            let Some(event) = event.as_object_mut() else {
                return Outcome::Invalid("an event is not a JSON object".to_owned());
            };
            let properties = event
                .entry("properties")
                .or_insert_with(|| Value::Object(Map::new()));
            let Some(properties) = properties.as_object_mut() else {
                return Outcome::Invalid("an event's properties are not a JSON object".to_owned());
            };
            properties.insert("$ip".to_owned(), Value::Null);
            properties.insert("$geoip_disable".to_owned(), Value::Bool(true));
        }
        let body = json!({ "api_key": urls.posthog_key, "batch": events }).to_string();
        let url = format!("{}/batch/", urls.posthog_host.trim_end_matches('/'));
        outcome(
            self.0
                .post(url)
                .header("Content-Type", "application/json")
                .send(body.as_bytes()),
        )
    }
}

/// `POST` to the DSN's envelope endpoint, with the DSN's key in `X-Sentry-Auth`.
struct Envelope(ureq::Agent);

impl Sender for Envelope {
    fn send(&self, item: &Item, urls: &Urls) -> Outcome {
        let Some(dsn) = urls.sentry() else {
            return Outcome::Hold;
        };
        let auth = format!(
            "Sentry sentry_version=7, sentry_key={}, sentry_client=vellum/{}",
            dsn.key,
            env!("CARGO_PKG_VERSION")
        );
        outcome(
            self.0
                .post(dsn.envelope_url)
                .header("Content-Type", "application/x-sentry-envelope")
                .header("X-Sentry-Auth", auth)
                .send(&item.body[..]),
        )
    }
}

/// `PUT {worker}/replays/<install id>/<game id>`, gzipped. The item's headers name both ids.
struct Replay(ureq::Agent);

impl Sender for Replay {
    fn send(&self, item: &Item, urls: &Urls) -> Outcome {
        if !urls.worker_on() {
            return Outcome::Hold;
        }
        let install = item.headers.get("install").map(String::as_str);
        let game = item.headers.get("game").map(String::as_str);
        let (Some(install), Some(game)) = (install, game) else {
            return Outcome::Invalid("a replay needs an install id and a game id".to_owned());
        };
        if !hex(install, 32) || !path_safe(game) {
            return Outcome::Invalid("a replay's install id or game id is malformed".to_owned());
        }
        let url = format!(
            "{}/replays/{install}/{game}",
            urls.worker_base.trim_end_matches('/')
        );
        outcome(
            self.0
                .put(url)
                .header("Content-Type", "application/gzip")
                .send(&item.body[..]),
        )
    }
}

/// `POST {worker}/bug-reports`, zipped, naming the build's commit, the platform and the install
/// id when there is one. The Worker answers 201 with the report's id.
struct Bundle(ureq::Agent);

impl Sender for Bundle {
    fn send(&self, item: &Item, urls: &Urls) -> Outcome {
        if !urls.worker_on() {
            return Outcome::Hold;
        }
        let Some(commit) = item.headers.get("commit").filter(|c| hex(c, 40)) else {
            return Outcome::Invalid("a bug report needs its build's 40-digit commit".to_owned());
        };
        let install = item.headers.get("install");
        if install.is_some_and(|i| !hex(i, 32)) {
            return Outcome::Invalid("a bug report's install id is malformed".to_owned());
        }
        let url = format!("{}/bug-reports", urls.worker_base.trim_end_matches('/'));
        let mut request = self
            .0
            .post(url)
            .header("Content-Type", "application/zip")
            .header("X-Vellum-Commit", commit)
            .header("X-Vellum-Platform", platform());
        if let Some(install) = install {
            request = request.header("X-Vellum-Install", install);
        }
        let answer = request.send(&item.body[..]);
        let mut answer = match answer {
            Ok(answer) if answer.status().is_success() => answer,
            other => return outcome(other),
        };
        let id = answer
            .body_mut()
            .read_to_string()
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|v| v.get("id")?.as_str().map(str::to_owned));
        match id {
            Some(id) => Outcome::Accepted { id },
            None => Outcome::Sent,
        }
    }
}

/// Whether `text` is `len` lowercase or uppercase hexadecimal digits.
fn hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `text` can stand as one path segment of a URL as it is, matching the intake Worker's
/// `[A-Za-z0-9._-]{1,128}` game id rule (a live replay file stem is `<secs>.<nanos>-<seed>`).
fn path_safe(text: &str) -> bool {
    (1..=128).contains(&text.len())
        && text != "."
        && !text.contains("..")
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_waits_as_long_as_the_registered_telemetry_limits() {
        let limits = vellum_net::registered("telemetry").expect("the uploader is registered");
        assert_eq!(limits, REQUEST_LIMITS);
        let agent = agent();
        let timeouts = agent.config().timeouts();
        assert_eq!(timeouts.global, Some(limits.total));
        assert_eq!(timeouts.connect, Some(limits.connect));
        assert_eq!(agent.config().timeout_per_read(), Some(limits.read));
    }
}
