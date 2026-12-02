//! Delegated commands: a cloud session asks the hub to have a fleet machine run one command of
//! `[pool.cloud.delegates]` (see [`crate::config::Delegate`]) and gets back what it printed and
//! the files it named, because those files exist only on fleet machines.
//!
//! 1. The session sends a [`DelegationRequest`] to `POST /cloud/v1/delegations` with its work
//!    token, and gets a [`DelegationQueued`].
//! 2. A fleet machine whose capabilities cover a delegate asks for work at the private route
//!    [`NEXT_ROUTE`] with a [`DelegationAsk`], and gets a [`DelegationJob`] or `null`. It checks
//!    the arguments against its own `ignite.toml` before it runs anything, runs the command, and
//!    sends the result to `PUT <DELEGATIONS_ROUTE>/<id>` as [`encode`] lays it out.
//! 3. The session reads `GET /cloud/v1/delegations/<id>?wait=<seconds>`: a [`DelegationPending`]
//!    with status 202 while the command has not finished, then the result as the fleet machine
//!    sent it, once.
//!
//! The hub holds requests and results in memory only: a request lives for minutes, and a
//! restarted hub loses at most the commands in flight, which the session sends again.

use serde::{Deserialize, Serialize};

use crate::ids::{CloudSessionId, TicketId};

/// The private route a fleet machine asks for a delegated command at.
pub const NEXT_ROUTE: &str = "/delegations/next";

/// The route under which requests are made and results are read (after `/cloud/v1` on the cloud
/// listener) and results are sent (`PUT <DELEGATIONS_ROUTE>/<id>` on the private listener).
pub const DELEGATIONS_ROUTE: &str = "/delegations";

/// The longest a session's read of a result waits for it, in seconds.
pub const MAX_WAIT_S: u32 = 20;

/// The most bytes of a result, its files included.
pub const MAX_RESULT_BYTES: u64 = 24 * 1024 * 1024;

/// The most bytes kept of what the command printed to each of its two streams.
pub const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

/// The most files one result may carry.
pub const MAX_FILES: usize = 32;

/// `POST /cloud/v1/delegations`: run the delegate `name` with `args` after its program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationRequest {
    pub name: String,
    pub args: Vec<String>,
}

/// The reply to a [`DelegationRequest`]: the id to read the result at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationQueued {
    pub id: String,
}

/// Where a delegated command is while it has no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DelegationState {
    /// No machine has taken it yet.
    Queued,
    /// A machine runs it.
    Running,
}

/// The reply, with status 202, to a read of a result that is not there yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationPending {
    pub state: DelegationState,
    /// The machine running it, once one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

/// `POST /delegations/next`: the delegates this machine runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationAsk {
    pub names: Vec<String>,
}

/// A delegated command for a fleet machine to run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationJob {
    pub id: String,
    pub name: String,
    pub args: Vec<String>,
    /// The ticket and session that asked, for the machine's log.
    pub ticket: TicketId,
    pub session: CloudSessionId,
}

/// What a delegated command did, or why it was not run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationResult {
    /// The command's exit code; `None` when it was not run or was killed.
    #[serde(default)]
    pub exit: Option<i32>,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
    /// Why the command was not run or did not finish, such as a refused argument, a timeout or
    /// no machine taking it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The files the command named that are sent back, in the order of their bytes after the
    /// header (see [`encode`]).
    #[serde(default)]
    pub files: Vec<DelegationFile>,
    /// The machine that ran it.
    #[serde(default)]
    pub machine: String,
}

impl DelegationResult {
    /// A result that says only why the command was not run.
    pub fn failed(error: impl Into<String>) -> DelegationResult {
        DelegationResult {
            error: Some(error.into()),
            ..DelegationResult::default()
        }
    }
}

/// One file a result carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationFile {
    /// Its path under the delegate's root folder, with `/` between parts.
    pub path: String,
    /// The text the command printed for it, which the session replaces with where it saved the
    /// file.
    pub printed: String,
    pub bytes: u64,
}

/// A result and its files as one body: the result as one line of JSON, a newline, then each
/// file's bytes in turn, each as long as its [`DelegationFile::bytes`] says.
pub fn encode(result: &DelegationResult, contents: &[Vec<u8>]) -> Vec<u8> {
    let mut body = serde_json::to_vec(result).unwrap_or_default();
    body.push(b'\n');
    for content in contents {
        body.extend_from_slice(content);
    }
    body
}

/// A body [`encode`] laid out, with each file's bytes; an error for a body that does not add up.
pub fn decode(body: &[u8]) -> Result<(DelegationResult, Vec<&[u8]>), String> {
    let end = body
        .iter()
        .position(|&byte| byte == b'\n')
        .ok_or("the result has no header line")?;
    let result: DelegationResult = serde_json::from_slice(&body[..end])
        .map_err(|error| format!("the result's header: {error}"))?;
    if result.files.len() > MAX_FILES {
        return Err(format!("the result carries more than {MAX_FILES} files"));
    }
    let mut rest = &body[end + 1..];
    let mut files = Vec::with_capacity(result.files.len());
    for file in &result.files {
        if !is_relative_file(&file.path) {
            return Err(format!("`{}` is not a path under the root", file.path));
        }
        let length = usize::try_from(file.bytes).map_err(|_| "a file is too large")?;
        if length > rest.len() {
            return Err(format!("the result is cut off in `{}`", file.path));
        }
        let (content, after) = rest.split_at(length);
        files.push(content);
        rest = after;
    }
    if !rest.is_empty() {
        return Err("the result has bytes after its last file".to_owned());
    }
    Ok((result, files))
}

/// Whether `path` names a file under a folder and never leaves it: parts separated by `/`, none
/// empty, `.` or `..`, and no backslash or drive letter.
pub fn is_relative_file(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, bytes: u64) -> DelegationFile {
        DelegationFile {
            path: path.to_owned(),
            printed: format!("/root/{path}"),
            bytes,
        }
    }

    #[test]
    fn a_result_and_its_files_decode_as_they_were_encoded() {
        let result = DelegationResult {
            exit: Some(0),
            stdout: "/root/a/film/x.jpg\nrow 1: 0:01\n".to_owned(),
            files: vec![file("a/film/x.jpg", 3), file("a/timeline.txt", 0)],
            machine: "mac".to_owned(),
            ..DelegationResult::default()
        };
        let body = encode(&result, &[b"jpg".to_vec(), Vec::new()]);
        let (decoded, files) = decode(&body).unwrap();
        assert_eq!(decoded, result);
        assert_eq!(files, vec![&b"jpg"[..], &b""[..]]);
    }

    #[test]
    fn a_body_that_does_not_add_up_or_leaves_the_root_is_refused() {
        let one = |path: &str, bytes: u64| DelegationResult {
            files: vec![file(path, bytes)],
            ..DelegationResult::default()
        };
        assert!(decode(&encode(&one("a.jpg", 4), &[b"abc".to_vec()])).is_err());
        assert!(decode(&encode(&one("a.jpg", 2), &[b"abc".to_vec()])).is_err());
        assert!(decode(&encode(&one("../a.jpg", 3), &[b"abc".to_vec()])).is_err());
        assert!(decode(b"no header").is_err());
        for path in ["", "/a", "a//b", "a/./b", "a\\b", "C:/a"] {
            assert!(!is_relative_file(path), "{path}");
        }
    }
}
