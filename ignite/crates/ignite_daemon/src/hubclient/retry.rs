//! Retries requests while the hub is starting or unavailable.

use std::time::Duration;

use ignite_core::traits::{Error, Result};

use super::{Answer, HubClient, MAX_RETRY_PAUSE};

impl HubClient {
    /// Sends a request, trying again while the hub cannot be reached or answers with a server
    /// error: `retries` times, and for as long as [`HubClient::restart_window`] while the hub
    /// looks like it is restarting ([`restarting_status`], [`restarting_error`]), counted from the
    /// first failure that looked like a restart. A 401 is sent
    /// again once, after the token is read again ([`HubClient::reading_token_from`]); `send`
    /// builds each request afresh, so the new token goes with it.
    pub(super) fn with_retries(
        &self,
        path: &str,
        success_body_limit: Option<u64>,
        send: impl Fn() -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Answer> {
        // The window starts at the first failure that looks like a restart, not at the first try.
        // A `/feed` long poll or a slow request could already have run past the window when the
        // hub restarted under it, and then had only `retries` tries, three seconds of pauses, to
        // outlast a restart that took four.
        let mut restart_seen: Option<std::time::Instant> = None;
        let mut last;
        let mut attempt: u32 = 0;
        let mut reread = false;
        loop {
            if attempt > 0 {
                std::thread::sleep((self.retry_pause * attempt).min(MAX_RETRY_PAUSE));
            }
            let restarting = match send() {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let mut body = response.into_body();
                    let body = match success_body_limit.filter(|_| (200..=299).contains(&status)) {
                        Some(limit) => body.with_config().limit(limit).read_to_vec(),
                        None => body.read_to_vec(),
                    }
                    .map_err(|e| Error::Unreachable(format!("{path}: {e}")));
                    match body {
                        Ok(_) if status == 401 && !reread && self.reread_token() => {
                            reread = true;
                            eprintln!(
                                "ignite: the hub refused this machine's token at {path}; \
                                 sending it again with the token read again"
                            );
                            continue;
                        }
                        Ok(body) if status < 500 => return Ok(Answer { status, body }),
                        Ok(body) => {
                            last = format!("{status} {}", String::from_utf8_lossy(&body));
                            restarting_status(status)
                        }
                        Err(Error::Unreachable(message)) => {
                            last = message;
                            false
                        }
                        Err(error) => return Err(error),
                    }
                }
                Err(error) => {
                    last = error.to_string();
                    restarting_error(&error)
                }
            };
            attempt += 1;
            let since_restart = match restart_seen {
                Some(at) => at.elapsed(),
                None if restarting => {
                    restart_seen = Some(std::time::Instant::now());
                    Duration::ZERO
                }
                None => Duration::ZERO,
            };
            if !self.tries_again(attempt, restarting, since_restart) {
                break;
            }
        }
        Err(Error::Unreachable(format!(
            "the hub at {}{path}: {last}",
            self.base
        )))
    }

    /// Whether a request that has failed `attempt` times, the last time with a failure that
    /// looks like a restart if `restarting`, is sent again `elapsed` after its first failure that
    /// looked like a restart.
    pub(super) fn tries_again(&self, attempt: u32, restarting: bool, elapsed: Duration) -> bool {
        attempt <= self.retries || (restarting && elapsed < self.restart_window)
    }
}

/// Whether a status says that nothing listens behind the hub's proxy, as `tailscale serve`
/// answers while the hub restarts.
fn restarting_status(status: u16) -> bool {
    matches!(status, 502..=504)
}

/// Whether a failed request says that nothing listens at the hub's address yet: the connection
/// was refused, or cut before an answer, as when the hub stops mid-request. A hub that stops
/// while a request body is still being sent shows as a broken pipe.
fn restarting_error(error: &ureq::Error) -> bool {
    use std::io::ErrorKind;
    match error {
        ureq::Error::ConnectionFailed => true,
        ureq::Error::Io(io) => matches!(
            io.kind(),
            ErrorKind::ConnectionRefused
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::UnexpectedEof
        ),
        _ => false,
    }
}
