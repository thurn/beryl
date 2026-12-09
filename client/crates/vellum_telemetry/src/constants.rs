//! Everything that names a place data is sent to, and the limits of the spool and the uploader.
//!
//! The `PostHog` project key and the Sentry DSN are public by design (a build carries them), and
//! they are the only keys in the repository. The Worker's address is a placeholder until it is
//! deployed. A destination whose value is empty,
//! or whose host ends in `.invalid`, is switched off: nothing is spooled or sent for it.

use std::time::Duration;

/// `PostHog`'s US ingestion host, which analytics batches are posted to.
pub const POSTHOG_HOST: &str = "https://us.i.posthog.com";
/// The `PostHog` project's public key. Empty turns analytics off.
pub const POSTHOG_PROJECT_KEY: &str = "phc_vDj2NowdUCp9FNytqCbsU7nm9J78QzNbUqCrqnTE9MZ9";
/// The Sentry project's DSN, of the form `https://<key>@<host>/<project>`. Empty turns crash
/// reports off.
pub const SENTRY_DSN: &str = "https://b370359d0b4e6ee5fd8086a4383adaef@o4512572790538240.ingest.us.sentry.io/4512572814721024";
/// The intake Worker, which receives replays and bug reports. Empty or a `.invalid` host turns
/// both off.
pub const WORKER_BASE: &str = "https://intake.invalid";

/// The most bytes the spool holds; past it the least important items are dropped.
pub const SPOOL_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// The most items the spool holds.
pub const SPOOL_MAX_FILES: usize = 500;

/// The most crash items written to the spool on one day (UTC); further ones are dropped, so that
/// a version that crashes at every start cannot use up the month's allowance.
pub const MAX_CRASHES_PER_DAY: u32 = 5;

/// The wait after a destination's first failure, doubled after each further one.
pub const FIRST_DELAY: Duration = Duration::from_secs(5);
/// The longest wait between attempts.
pub const MAX_DELAY: Duration = Duration::from_secs(3600);
/// How long the app's exit waits for the uploader.
pub const EXIT_FLUSH: Duration = Duration::from_secs(2);

/// How long analytics events wait in memory before they are written as one item.
pub const BATCH_INTERVAL: Duration = Duration::from_secs(30);
/// How many analytics events are written as one item at most.
pub const BATCH_EVENTS: usize = 50;

/// How long one request may take, and how long it may wait to connect and between reads. Replays
/// and bug reports run to a few megabytes.
pub const REQUEST_LIMITS: vellum_net::Limits = vellum_net::Limits::TELEMETRY;

/// Where the uploader sends each kind of item. A build takes it from the constants
/// ([`Urls::from_constants`]); a test or a story builds one that points at its stub server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Urls {
    /// `PostHog`'s host, without a trailing slash.
    pub posthog_host: String,
    /// The `PostHog` project's public key.
    pub posthog_key: String,
    /// The Sentry DSN.
    pub sentry_dsn: String,
    /// The intake Worker's origin, without a trailing slash.
    pub worker_base: String,
}

impl Urls {
    /// The destinations this build was made with.
    #[must_use]
    pub fn from_constants() -> Self {
        Self {
            posthog_host: POSTHOG_HOST.to_owned(),
            posthog_key: POSTHOG_PROJECT_KEY.to_owned(),
            sentry_dsn: SENTRY_DSN.to_owned(),
            worker_base: WORKER_BASE.to_owned(),
        }
    }

    /// No destination at all, for a run that must send nothing.
    #[must_use]
    pub fn none() -> Self {
        Self {
            posthog_host: String::new(),
            posthog_key: String::new(),
            sentry_dsn: String::new(),
            worker_base: String::new(),
        }
    }

    /// Whether analytics batches have somewhere to go.
    #[must_use]
    pub fn analytics_on(&self) -> bool {
        on(&self.posthog_host) && !self.posthog_key.is_empty()
    }

    /// Sentry's envelope endpoint and key, when the DSN is set and well formed.
    #[must_use]
    pub fn sentry(&self) -> Option<Dsn> {
        Dsn::parse(&self.sentry_dsn)
    }

    /// Whether replays and bug reports have somewhere to go.
    #[must_use]
    pub fn worker_on(&self) -> bool {
        on(&self.worker_base)
    }

    /// Whether any destination exists. The client asks the Analytics question only when one
    /// does.
    #[must_use]
    pub fn any_destination(&self) -> bool {
        self.analytics_on() || self.sentry().is_some() || self.worker_on()
    }
}

/// Whether `origin` names a real host: not empty, and not under the reserved `.invalid` domain.
fn on(origin: &str) -> bool {
    let Some(host) = authority(origin) else {
        return false;
    };
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or(host);
    !host.is_empty() && !host.ends_with(".invalid") && host != "invalid"
}

/// The `host[:port]` part of `scheme://host[:port]/path`.
fn authority(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    Some(rest.split('/').next().unwrap_or(rest))
}

/// A Sentry DSN taken apart: where envelopes and minidumps go and the key that authorizes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dsn {
    /// `scheme://host[:port][/path]/api/<project>/envelope/`.
    pub envelope_url: String,
    /// `scheme://host[:port][/path]/api/<project>/minidump/?sentry_key=<key>`: the minidump
    /// endpoint takes its key in the query, since its body is a form.
    pub minidump_url: String,
    /// The DSN's public key.
    pub key: String,
}

impl Dsn {
    /// Parses `scheme://<key>@<host>[:port][/path]/<project>`. Anything else, or a `.invalid`
    /// host, is no DSN.
    #[must_use]
    pub fn parse(dsn: &str) -> Option<Self> {
        let (scheme, rest) = dsn.split_once("://")?;
        let (key, rest) = rest.split_once('@')?;
        let key = key.split(':').next().unwrap_or(key);
        let (host_and_path, project) = rest.trim_end_matches('/').rsplit_once('/')?;
        if key.is_empty() || project.is_empty() || !on(&format!("{scheme}://{host_and_path}")) {
            return None;
        }
        Some(Self {
            envelope_url: format!("{scheme}://{host_and_path}/api/{project}/envelope/"),
            minidump_url: format!(
                "{scheme}://{host_and_path}/api/{project}/minidump/?sentry_key={key}"
            ),
            key: key.to_owned(),
        })
    }
}

/// The platform a bug report names in `X-Vellum-Platform`.
#[must_use]
pub const fn platform() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos-arm64"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "windows-x64"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x64"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn platform_is_linux_x64_on_linux_x86_64() {
        assert_eq!(platform(), "linux-x64");
    }

    #[test]
    fn a_dsn_names_its_envelope_endpoint() {
        let dsn = Dsn::parse("https://abc@o1.ingest.sentry.io/42").unwrap();
        assert_eq!(
            dsn.envelope_url,
            "https://o1.ingest.sentry.io/api/42/envelope/"
        );
        assert_eq!(dsn.key, "abc");
        assert_eq!(
            dsn.minidump_url,
            "https://o1.ingest.sentry.io/api/42/minidump/?sentry_key=abc"
        );
        let dsn = Dsn::parse("http://k@127.0.0.1:9000/sub/1").unwrap();
        assert_eq!(
            dsn.envelope_url,
            "http://127.0.0.1:9000/sub/api/1/envelope/"
        );
        assert_eq!(Dsn::parse(""), None);
        assert_eq!(Dsn::parse("https://k@x.invalid/1"), None);
    }

    #[test]
    fn the_built_in_keys_are_well_formed_or_empty() {
        assert!(POSTHOG_PROJECT_KEY.is_empty() || POSTHOG_PROJECT_KEY.starts_with("phc_"));
        assert!(SENTRY_DSN.is_empty() || Dsn::parse(SENTRY_DSN).is_some());
    }
}
