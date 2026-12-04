//! The HTTP requests the updater makes, behind the [`Http`] trait so that a test can answer them
//! without a network, and the real client, [`Ureq`].

use std::io::{self, Read};
use std::time::Duration;

/// One GET request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    /// The whole address, such as `https://<host>/files/<sha256>`.
    pub url: &'a str,
    /// The `ETag` of the last answer to the same address, sent as `If-None-Match` so that an
    /// unchanged manifest comes back as a 304 with no body.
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
    /// When no answer arrives: the connection fails or times out.
    fn get(&self, request: &Request<'_>) -> io::Result<Response>;
}

/// The longest the updater waits for a connection to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The longest one read of a body may wait. Closing the app joins the updater thread, which
/// sees the stop flag only between reads, so this bounds how long a close can wait. A download
/// cut off by it resumes where it stopped.
pub const READ_TIMEOUT: Duration = Duration::from_secs(1);

/// The TLS the downloads use: the system's, except on Android, which has none a Rust crate can
/// link (Cargo.toml).
#[cfg(not(target_os = "android"))]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::NativeTls;
#[cfg(target_os = "android")]
const TLS: ureq::tls::TlsProvider = ureq::tls::TlsProvider::Rustls;

/// The user agent for the build of commit `sha`: `Beryl/<first 12 characters of the sha>`.
/// It is the only thing a request says about the install.
pub fn user_agent(sha: &str) -> String {
    format!("Beryl/{}", sha.get(..12).unwrap_or(sha))
}

/// The real HTTP client. It sends the user agent and the two headers in [`Request`], and no
/// cookies: `ureq` is built without its cookie feature.
///
/// The card images in `beryl_art` use the same client with a configuration of their own. The
/// two are not shared, because `beryl_art` is in the engine's workspace and this crate in the
/// client's.
pub struct Ureq {
    agent: ureq::Agent,
}

impl Ureq {
    /// A client for the build of commit `sha`.
    pub fn new(sha: &str) -> Ureq {
        let agent = ureq::Agent::config_builder()
            .user_agent(user_agent(sha))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_per_read(Some(READ_TIMEOUT))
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
        let response = call.call().map_err(io::Error::other)?;
        let status = response.status().as_u16();
        let etag = response
            .headers()
            .get("etag")
            .and_then(|value| value.to_str().ok())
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
    fn the_user_agent_names_only_the_commit() {
        assert_eq!(
            user_agent("0123456789abcdef0123456789abcdef01234567"),
            "Beryl/0123456789ab"
        );
        assert_eq!(user_agent("short"), "Beryl/short");
    }
}
