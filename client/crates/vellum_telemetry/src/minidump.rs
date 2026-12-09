//! Minidumps of native crashes on the desktop: a fault in a graphics driver, a stack overflow or
//! an abort, which never reach a panic hook and so never become a [`crate::crash`] event.
//!
//! At start the app launches a monitor, which is the same executable started again with
//! [`MONITOR_FLAG`] and the path of a local socket, and connects to it. The monitor runs
//! [`serve`], and the app attaches a crash handler with [`Telemetry::watch_native_crashes`].
//! When the app faults, its handler asks the monitor to write the crashed process's minidump.
//! On macOS and Windows AMD64, the monitor rebuilds the dump from symbolication fields before
//! spooling it through the same daily limit as panic reports. It exits after writing the dump,
//! when the app's connection closes, or when no app connects within [`CONNECT_DEADLINE`].
//!
//! The monitor learns what to write from a message the app sends at start and again whenever it
//! changes ([`Watch::update`]): the data folder, the consent, the Sentry DSN and the item's
//! headers, which are the common properties of [`crate::Facts`], the build's commit and the
//! install id. The uploader posts the item to Sentry's minidump endpoint as a form
//! ([`multipart`]), with each header as a tag.
//!
//! The phones report Rust panics only, so there the crash handler and the monitor are compiled
//! out, and only the sender exists.

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
mod native;
#[cfg(any(target_os = "macos", all(windows, target_arch = "x86_64")))]
mod sanitize;

use std::path::PathBuf;
use std::time::Duration;

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use serde::{Deserialize, Serialize};

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
pub use self::native::{Watch, serve};
#[cfg(all(windows, target_arch = "x86_64"))]
use self::sanitize::captured;
#[cfg(any(target_os = "macos", all(windows, target_arch = "x86_64")))]
use self::sanitize::sanitized;
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    all(windows, not(target_arch = "x86_64"))
))]
use self::sanitized as captured;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use crate::consent::Consent;
use crate::spool::{Headers, Item};
use crate::uploader::{Outcome, Sender, outcome};
use crate::{Telemetry, Urls, lock};

/// The flag that starts the executable as the monitor, followed by the socket's path. `main`
/// handles it before anything else, so the monitor never creates a window or a Dock icon.
pub const MONITOR_FLAG: &str = "--crash-monitor";

/// The form field that carries the minidump, as Sentry's minidump endpoint names it.
pub const FILE_FIELD: &str = "upload_file_minidump";

/// How long the monitor waits for the app to connect before it exits.
pub const CONNECT_DEADLINE: Duration = Duration::from_secs(10);

/// The platforms whose native dump format we can reduce to symbolication fields.
pub(crate) const CAPTURE_SUPPORTED: bool = cfg!(any(
    target_os = "macos",
    all(windows, target_arch = "x86_64")
));

#[cfg(not(any(target_os = "macos", all(windows, target_arch = "x86_64"))))]
fn sanitized(_dump: &[u8]) -> Option<Vec<u8>> {
    None
}

/// The kind of the one message the app sends the monitor: its [`MonitorState`] as JSON.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
const STATE_MESSAGE: u32 = 1;

/// What the monitor needs in order to write a dump: where, whether it may, and what headers the
/// item carries.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct MonitorState {
    data: PathBuf,
    sentry_dsn: String,
    asked: bool,
    crash_reports: bool,
    gameplay_logs: bool,
    headers: Headers,
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
impl MonitorState {
    fn consent(&self) -> Consent {
        Consent {
            asked: self.asked,
            crash_reports: self.crash_reports,
            gameplay_logs: self.gameplay_logs,
        }
    }

    fn urls(&self) -> Urls {
        Urls {
            sentry_dsn: self.sentry_dsn.clone(),
            ..Urls::none()
        }
    }
}

impl Telemetry {
    /// The headers a minidump written now carries: the common properties, the build's commit
    /// (among them once the app has set it) and the install id when one exists.
    #[must_use]
    pub fn minidump_headers(&self) -> Headers {
        let mut headers: Headers = self
            .facts()
            .properties()
            .into_iter()
            .map(|(key, value)| {
                let text = match value {
                    serde_json::Value::String(text) => text,
                    other => other.to_string(),
                };
                (key, text)
            })
            .collect();
        for key in ["cpu_brand", "adapter_name"] {
            if let Some(value) = headers.get_mut(key) {
                *value = self.inner.scrubber.scrub(value);
            }
        }
        if let Some(id) = lock(&self.inner.install_id).as_ref() {
            headers.insert("install".to_owned(), id.as_str().to_owned());
        }
        headers
    }

    /// The monitor's state as of now.
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    fn monitor_state(&self) -> MonitorState {
        let consent = self.consent();
        MonitorState {
            data: self.data().to_owned(),
            sentry_dsn: self.urls().sentry_dsn.clone(),
            asked: consent.asked,
            crash_reports: consent.crash_reports,
            gameplay_logs: consent.gameplay_logs,
            headers: self.minidump_headers(),
        }
    }
}

/// `POST`s a minidump to the DSN's minidump endpoint as a form, with the dump in
/// [`FILE_FIELD`] and the item's headers as tags.
pub(crate) struct Minidump(pub(crate) ureq::Agent);

impl Sender for Minidump {
    fn send(&self, item: &Item, urls: &Urls) -> Outcome {
        let Some(dsn) = urls.sentry() else {
            return Outcome::Hold;
        };
        // An earlier build can have left an unsanitized dump in the spool.
        let Some(dump) = sanitized(&item.body) else {
            return Outcome::Invalid("the minidump could not be sanitized".to_owned());
        };
        let boundary = boundary();
        let body = multipart(&boundary, &fields(&item.headers), &dump);
        outcome(
            self.0
                .post(dsn.minidump_url)
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .send(&body[..]),
        )
    }
}

/// The form fields a minidump's headers become: each header as `sentry[tags][<name>]`, and the
/// commit and the channel also as the event's release and environment. A header whose name is
/// not lowercase letters, digits and underscores is left out, since it would need quoting.
#[must_use]
pub fn fields(headers: &Headers) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    for (name, value) in headers {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            continue;
        }
        fields.push((format!("sentry[tags][{name}]"), value.clone()));
    }
    if let Some(commit) = headers.get("commit") {
        fields.push(("sentry[release]".to_owned(), commit.clone()));
    }
    if let Some(channel) = headers.get("channel") {
        fields.push(("sentry[environment]".to_owned(), channel.clone()));
    }
    fields
}

/// A `multipart/form-data` body: one part per field, then the dump as the file
/// [`FILE_FIELD`]. `boundary` must occur in no value and not in the dump, which a random one
/// ([`boundary`]) all but guarantees.
#[must_use]
pub fn multipart(boundary: &str, fields: &[(String, String)], dump: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(dump.len() + 256 * (fields.len() + 1));
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{FILE_FIELD}\"; \
             filename=\"minidump.dmp\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(dump);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// A boundary of 128 random bits, or of the time when the generator fails.
fn boundary() -> String {
    let mut bits = [0u8; 16];
    if getrandom::fill(&mut bits).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        bits = nanos.to_le_bytes();
    }
    format!("vellum-minidump-{:032x}", u128::from_le_bytes(bits))
}

/// Where a monitor's socket goes. The name is unique per launch, not only per process, so that
/// after a library swap the old monitor's cleanup cannot remove the new monitor's socket. On
/// macOS a socket's path must be under 104 bytes, which a temporary folder that a test or a
/// sandbox chose can exceed, so there `/tmp` stands in for a long one.
#[must_use]
pub fn socket_path() -> PathBuf {
    static LAUNCHES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let launch = LAUNCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = format!("vellum-crash-{}-{launch}.sock", std::process::id());
    let temporary = std::env::temp_dir().join(&name);
    if cfg!(unix) && temporary.as_os_str().len() >= 100 {
        return PathBuf::from("/tmp").join(name);
    }
    temporary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    #[test]
    fn a_form_carries_each_tag_and_the_dump() {
        let headers: Headers = [
            ("commit", "abc"),
            ("channel", "beta"),
            ("install", "0123"),
            ("Bad Name", "x"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let body = multipart("B", &fields(&headers), b"MDMP\x00\x01");
        let expected = "--B\r\nContent-Disposition: form-data; name=\"sentry[tags][channel]\"\r\n\r\nbeta\r\n\
             --B\r\nContent-Disposition: form-data; name=\"sentry[tags][commit]\"\r\n\r\nabc\r\n\
             --B\r\nContent-Disposition: form-data; name=\"sentry[tags][install]\"\r\n\r\n0123\r\n\
             --B\r\nContent-Disposition: form-data; name=\"sentry[release]\"\r\n\r\nabc\r\n\
             --B\r\nContent-Disposition: form-data; name=\"sentry[environment]\"\r\n\r\nbeta\r\n\
             --B\r\nContent-Disposition: form-data; name=\"upload_file_minidump\"; \
             filename=\"minidump.dmp\"\r\nContent-Type: application/octet-stream\r\n\r\n\
             MDMP\x00\x01\r\n--B--\r\n";
        assert_eq!(String::from_utf8(body).unwrap(), expected);
    }

    #[test]
    fn the_socket_path_fits_a_unix_socket() {
        let first = socket_path();
        assert!(first.as_os_str().len() < 104);
        assert_ne!(first, socket_path());
    }

    #[test]
    fn the_sender_discards_a_dump_it_cannot_sanitize() {
        let sender = Minidump(crate::uploader::agent());
        let item = Item {
            kind: Kind::Minidump,
            unix_ms: 0,
            path: PathBuf::new(),
            headers: Headers::new(),
            body: b"MDMP\x00\x01".to_vec(),
        };
        let urls = Urls {
            sentry_dsn: "http://key@127.0.0.1:9/1".to_owned(),
            ..Urls::none()
        };
        assert!(matches!(sender.send(&item, &urls), Outcome::Invalid(_)));
    }
}
