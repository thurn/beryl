//! A cloud session's side of the hub's cloud listener: trading the one-time code its prompt
//! carries for the session's tokens, and keeping them in a file that only the container's user
//! can read (see [`ignite_core::protocol::cloud`]).
//!
//! The file is the [`CloudSessionFile`] in the cloud folder, `/run/ignite-cloud/session.json`
//! unless `IGNITE_CLOUD_DIR` names another folder. `ignite start <ticket> --cloud-code <code>
//! --cloud-hub <address>` writes it, and while it exists the ticket verbs send their requests to
//! the cloud listener with the work token instead of to the hub's private API.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ignite_core::protocol::cloud::{
    CLOUD_DIR, CLOUD_DIR_VARIABLE, CloudSessionFile, ExchangeReply, ExchangeRequest, SESSION_FILE,
};
use ignite_core::traits::{Error, Result};

/// How long the exchange may take before it counts as unreachable.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(30);

/// The folder a cloud session keeps its tokens in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudDir {
    pub path: PathBuf,
}

impl CloudDir {
    /// The folder `IGNITE_CLOUD_DIR` names, or `/run/ignite-cloud`.
    pub fn from_env(lookup: impl Fn(&str) -> Option<String>) -> CloudDir {
        let path = lookup(CLOUD_DIR_VARIABLE)
            .filter(|dir| !dir.is_empty())
            .map_or_else(|| PathBuf::from(CLOUD_DIR), PathBuf::from);
        CloudDir { path }
    }

    /// The file that holds the session.
    pub fn file(&self) -> PathBuf {
        self.path.join(SESSION_FILE)
    }

    /// The session saved here, or `None` outside a cloud session. A file that cannot be read
    /// or parsed is an error, so a broken session never falls back to the private API.
    pub fn load(&self) -> Result<Option<CloudSessionFile>> {
        let file = self.file();
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(Error::Io(format!("{}: {error}", file.display()))),
        };
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| Error::Invalid(format!("{}: {error}", file.display())))
    }

    /// Saves `session`, replacing any saved before, in a file only its owner can read, in a
    /// folder only its owner can open.
    pub fn save(&self, session: &CloudSessionFile) -> Result<()> {
        let io =
            |path: &Path, error: std::io::Error| Error::Io(format!("{}: {error}", path.display()));
        create_private_dir(&self.path).map_err(|e| io(&self.path, e))?;
        let file = self.file();
        let partial = self.path.join(format!("{SESSION_FILE}.partial"));
        let text = serde_json::to_string_pretty(session)
            .map_err(|error| Error::Invalid(error.to_string()))?;
        let _ = std::fs::remove_file(&partial);
        write_private(&partial, text.as_bytes()).map_err(|e| io(&partial, e))?;
        std::fs::rename(&partial, &file).map_err(|e| io(&file, e))
    }
}

#[cfg(unix)]
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Writes `bytes` to a new file at `path` that only its owner can read or write.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// The HTTP client for a cloud session's requests to the hub's cloud listener at `listener`:
/// the code exchange, the daemon's [`crate::cloud_hub::CloudHub`], delegated commands and the
/// ticket commands.
///
/// It checks the listener's certificate and host name against the operating system's trust
/// store. A cloud container reaches the internet through its provider's proxy, which presents
/// certificates of its own authority. The container trusts that authority, but Mozilla's list,
/// which ureq checks by default, does not hold it, so the exchange failed with `UnknownIssuer`
/// while `curl` in the same container succeeded. The proxy comes from the environment
/// (`HTTPS_PROXY`), except for a listener on this machine. Each request may take `timeout` at
/// most, and none is redirected, so the token is sent only to the listener.
pub fn agent(listener: &str, timeout: Option<Duration>) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let mut config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(timeout)
        .tls_config(tls);
    if ["//127.0.0.1", "//localhost", "//[::1]"]
        .iter()
        .any(|local| listener.contains(local))
    {
        config = config.proxy(None);
    }
    config.build().into()
}

/// Trades `code` at the cloud listener `listener` for the session's tokens, once.
pub fn exchange(listener: &str, code: &str) -> Result<CloudSessionFile> {
    let listener = listener.trim_end_matches('/').to_owned();
    let url = format!(
        "{listener}{}/exchange",
        ignite_core::protocol::cloud::CLOUD_PREFIX
    );
    let agent = agent(&listener, Some(EXCHANGE_TIMEOUT));
    let body = serde_json::to_vec(&ExchangeRequest {
        code: code.trim().to_owned(),
    })
    .map_err(|error| Error::Invalid(error.to_string()))?;
    let mut response = agent
        .post(&url)
        .header("Content-Type", "application/json")
        .send(&body[..])
        .map_err(|error| Error::Unreachable(format!("{url}: {error}")))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| Error::Unreachable(format!("{url}: {error}")))?;
    match status {
        200 => {
            let tokens: ExchangeReply = serde_json::from_str(&text)
                .map_err(|error| Error::Invalid(format!("the hub's exchange reply: {error}")))?;
            Ok(CloudSessionFile { listener, tokens })
        }
        // The hub says nothing about why, so neither can this.
        401 => Err(Error::Invalid(
            "the hub refused the code: it was used already, has expired, or was never issued"
                .to_owned(),
        )),
        _ if status >= 500 => Err(Error::Unreachable(format!("{url} answered {status}"))),
        _ => Err(Error::Invalid(format!("{url} answered {status}: {text}"))),
    }
}

#[cfg(test)]
#[path = "cloud_tests.rs"]
mod tests;
