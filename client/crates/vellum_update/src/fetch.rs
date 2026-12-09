//! The HTTP requests the updater makes, behind the [`Http`] trait so that a test can answer them
//! without a network, and the real client, [`Ureq`].

use std::io::{self, Read};
use std::time::Duration;

use vellum_net::Limits;

/// One GET request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    /// The whole address, such as `https://<host>/files/<sha256>`.
    pub url: &'a str,
    /// The public `ETag` validator for `url`, sent as `If-None-Match` so that an unchanged
    /// manifest comes back as a 304 with no body.
    pub etag: Option<&'a str>,
    /// The first byte wanted. Above zero it is sent as `Range: bytes=<from>-`, to resume a
    /// download whose start is already on disk.
    pub from: u64,
}

/// The answer to a [`Request`].
pub struct Response {
    /// The HTTP status: 200, 206 for a range, 304 for unchanged, or an error status.
    pub status: u16,
    /// The answer's `ETag`, if it had one.
    pub etag: Option<String>,
    /// The body, read as it arrives.
    pub body: Box<dyn Read + Send>,
}

/// Something that makes GET requests: [`Ureq`] in a build, a stub in tests.
pub trait Http: Send {
    /// Sends `request` and returns the answer once its headers have arrived. An error status
    /// is an answer, not an error.
    ///
    /// # Errors
    ///
    /// When no answer arrives: the connection fails or times out. A failed connection's own I/O
    /// error, such as a refused connection, comes back as it is.
    fn get(&self, request: &Request<'_>) -> io::Result<Response>;
}

/// The longest one read of a body may wait. Closing the app joins the updater thread, which
/// sees the stop flag only between reads, so this bounds how long a close can wait. A download
/// cut off by it resumes where it stopped.
pub const READ_TIMEOUT: Duration = Limits::UPDATES.read;

/// The TLS the downloads use: the system's, except on Android, which has none a Rust crate can
/// link (Cargo.toml).
#[cfg(not(target_os = "android"))]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::NativeTls;
#[cfg(target_os = "android")]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::Rustls;

/// Formats a lowercase SHA-256 hex digest as a strong HTTP `ETag` validator.
pub(crate) fn public_etag(sha256_hex: &str) -> String {
    format!("\"{sha256_hex}\"")
}

/// The user agent for the build of commit `sha`: `Vellum/<first 12 characters of the sha>`.
/// It is the only thing a request says about the install.
pub fn user_agent(sha: &str) -> String {
    format!("Vellum/{}", sha.get(..12).unwrap_or(sha))
}

/// The real HTTP client. It sends the user agent and the two headers in [`Request`], and no
/// cookies: `ureq` is built without its cookie feature.
///
/// The card images in `vellum_art` use the same client with a configuration of their own. The
/// two are not shared, because `vellum_art` is in the engine's workspace and this crate in the
/// client's.
pub struct Ureq {
    agent: ureq::Agent,
}

impl Ureq {
    /// A client for the build of commit `sha`, bounded by the registered `Limits::UPDATES`.
    pub fn new(sha: &str) -> Ureq {
        Ureq::within(sha, Limits::UPDATES)
    }

    /// A client for the build of commit `sha` bounded by `limits`, which a test makes short.
    /// `limits.total` bounds the wait for the response's headers, not the body (see
    /// `Limits::UPDATES`).
    pub fn within(sha: &str, limits: Limits) -> Ureq {
        Ureq::with_transport(sha, limits, true)
    }

    #[cfg(test)]
    pub(crate) fn loopback(sha: &str) -> Ureq {
        Ureq::with_transport(sha, Limits::UPDATES, false)
    }

    fn with_transport(sha: &str, limits: Limits, require_https: bool) -> Ureq {
        let agent = ureq::Agent::config_builder()
            .user_agent(user_agent(sha))
            .https_only(require_https)
            // The compiled update host is the only origin that receives updater requests.
            .max_redirects(0)
            .timeout_connect(Some(limits.connect))
            .timeout_per_read(Some(limits.read))
            .timeout_recv_response(Some(limits.total))
            // A 304 or a 416 is an answer the updater reads, not an error.
            .http_status_as_error(false)
            .tls_config(ureq::tls::TlsConfig::builder().provider(TLS).build())
            .build()
            .into();
        Ureq { agent }
    }
}

impl Http for Ureq {
    fn get(&self, request: &Request<'_>) -> io::Result<Response> {
        let mut call = self.agent.get(request.url);
        if let Some(etag) = request.etag {
            call = call.header("If-None-Match", etag);
        }
        if request.from > 0 {
            call = call.header("Range", format!("bytes={}-", request.from));
        }
        let response = call.call().map_err(ureq::Error::into_io)?;
        let status = response.status().as_u16();
        let etag = response
            .headers()
            .get("etag")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        Ok(Response {
            status,
            etag,
            body: Box::new(response.into_body().into_reader()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_require_https_and_stay_on_the_update_host() {
        let client = Ureq::new("sha");
        let request = Request {
            url: "http://127.0.0.1:1/manifest.json",
            etag: None,
            from: 0,
        };
        let error = client.get(&request).err().expect("HTTP must be refused");
        assert!(matches!(
            error.get_ref().and_then(|error| error.downcast_ref()),
            Some(ureq::Error::RequireHttpsOnly(_))
        ));
        assert_eq!(client.agent.config().max_redirects(), 0);
    }

    #[test]
    fn the_client_waits_as_long_as_the_registered_update_limits() {
        let limits = vellum_net::registered("updates").expect("the updater is registered");
        assert_eq!(limits, Limits::UPDATES);
        let client = Ureq::new("sha");
        let timeouts = client.agent.config().timeouts();
        assert_eq!(timeouts.connect, Some(limits.connect));
        assert_eq!(timeouts.recv_response, Some(limits.total));
        assert_eq!(client.agent.config().timeout_per_read(), Some(limits.read));
        assert_eq!(READ_TIMEOUT, limits.read);
    }

    #[test]
    fn the_user_agent_names_only_the_commit() {
        assert_eq!(
            user_agent("0123456789abcdef0123456789abcdef01234567"),
            "Vellum/0123456789ab"
        );
        assert_eq!(user_agent("short"), "Vellum/short");
    }
}
