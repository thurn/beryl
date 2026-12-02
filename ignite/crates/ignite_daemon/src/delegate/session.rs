//! A cloud session's side of a delegated command: it sends the request to the hub's cloud
//! listener with its work token, waits for the result, and saves the files the result carries
//! under the delegate's root folder in the container, at the same place under it as on the
//! machine that ran the command.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ignite_core::config::Delegate;
use ignite_core::protocol::cloud::CloudSessionFile;
use ignite_core::protocol::delegation::{
    DELEGATIONS_ROUTE, DelegationPending, DelegationQueued, DelegationRequest, DelegationResult,
    MAX_RESULT_BYTES, MAX_WAIT_S, decode, is_relative_file,
};
use ignite_core::traits::{Error, Result};

/// The longest a session waits for one command, from its request to its result: the hub's wait
/// for a machine to take it, then for the machine to run it, and some slack.
pub const WAIT_FOR: Duration = Duration::from_secs(420);

/// What one request to the cloud listener may take, a read that waits included.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(MAX_WAIT_S as u64 + 60);

/// A finished command, its files saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    pub result: DelegationResult,
    /// Each file and where it was saved.
    pub saved: Vec<PathBuf>,
}

impl Finished {
    /// The command's output with each path it printed for a file replaced by where the file
    /// was saved here.
    pub fn stdout(&self) -> String {
        let mut text = self.result.stdout.clone();
        for (file, saved) in self.result.files.iter().zip(&self.saved) {
            text = text.replace(&file.printed, &saved.display().to_string());
        }
        text
    }
}

/// Has a fleet machine run the delegate `name` with `args`, and saves the files of its result
/// under `root`.
pub fn run(
    session: &CloudSessionFile,
    name: &str,
    args: &[String],
    root: &Path,
) -> Result<Finished> {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(REQUEST_TIMEOUT))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let bearer = format!("Bearer {}", session.tokens.work_token);
    let request = DelegationRequest {
        name: name.to_owned(),
        args: args.to_vec(),
    };
    let body = serde_json::to_vec(&request).map_err(|e| Error::Invalid(e.to_string()))?;
    let url = session.url(DELEGATIONS_ROUTE);
    let mut response = agent
        .post(&url)
        .header("Authorization", &bearer)
        .header("Content-Type", "application/json")
        .send(&body[..])
        .map_err(|error| Error::Unreachable(format!("{url}: {error}")))?;
    let status = response.status().as_u16();
    let text = read_text(&mut response, &url)?;
    if status != 200 {
        return Err(refusal(status, &text));
    }
    let queued: DelegationQueued = serde_json::from_str(&text)
        .map_err(|error| Error::Invalid(format!("the hub's reply: {error}")))?;
    let url = format!(
        "{}/{}?wait={MAX_WAIT_S}",
        session.url(DELEGATIONS_ROUTE),
        queued.id
    );
    let deadline = Instant::now() + WAIT_FOR;
    loop {
        let mut response = agent
            .get(&url)
            .header("Authorization", &bearer)
            .call()
            .map_err(|error| Error::Unreachable(format!("{url}: {error}")))?;
        let status = response.status().as_u16();
        if status == 200 {
            let body = response
                .body_mut()
                .with_config()
                .limit(MAX_RESULT_BYTES + 1)
                .read_to_vec()
                .map_err(|error| Error::Unreachable(format!("{url}: {error}")))?;
            return save(&body, root);
        }
        let text = read_text(&mut response, &url)?;
        if status != 202 {
            return Err(refusal(status, &text));
        }
        if Instant::now() >= deadline {
            let pending: Option<DelegationPending> = serde_json::from_str(&text).ok();
            let at = pending
                .and_then(|p| p.machine)
                .map_or_else(String::new, |m| format!(" on {m}"));
            return Err(Error::Unreachable(format!(
                "the command{at} sent no result within {} seconds",
                WAIT_FOR.as_secs()
            )));
        }
    }
}

/// Saves the files of the result `body` under `root`.
pub fn save(body: &[u8], root: &Path) -> Result<Finished> {
    let (result, contents) = decode(body).map_err(Error::Invalid)?;
    let mut saved = Vec::with_capacity(contents.len());
    for (file, content) in result.files.iter().zip(contents) {
        // `decode` checked this already; checked again where the path is joined.
        if !is_relative_file(&file.path) {
            return Err(Error::Invalid(format!("`{}` leaves the root", file.path)));
        }
        let path = file
            .path
            .split('/')
            .fold(root.to_path_buf(), |path, part| path.join(part));
        let io = |error: std::io::Error| Error::Io(format!("{}: {error}", path.display()));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(&path, content).map_err(io)?;
        saved.push(path);
    }
    Ok(Finished { result, saved })
}

/// The folder a delegate's files are saved under in this container.
pub fn local_root(delegate: &Delegate) -> Result<PathBuf> {
    let home = ignite_core::config::home_dir(|name| std::env::var_os(name))
        .ok_or_else(|| Error::Invalid("neither HOME nor USERPROFILE is set".to_owned()))?;
    Ok(delegate.root(|name| std::env::var(name).ok(), &home))
}

fn read_text(response: &mut ureq::http::Response<ureq::Body>, url: &str) -> Result<String> {
    response
        .body_mut()
        .read_to_string()
        .map_err(|error| Error::Unreachable(format!("{url}: {error}")))
}

fn refusal(status: u16, text: &str) -> Error {
    let message = serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_owned))
        .unwrap_or_else(|| text.to_owned());
    match status {
        401 => Error::Invalid(
            "the hub refused the session's token: the ticket may have landed, been released or \
             closed, or the token expired"
                .to_owned(),
        ),
        404 => Error::NotFound(format!(
            "the hub has no such delegated command; the hub may have restarted, so run it again \
             ({message})"
        )),
        _ if status >= 500 => Error::Unreachable(format!("the hub answered {status}: {message}")),
        _ => Error::Invalid(format!("the hub answered {status}: {message}")),
    }
}
