//! `ignite start <ticket> --cloud-code <code> --cloud-hub <address>`: the first command of a
//! cloud session. It trades the one-time code from the session's prompt for the session's
//! tokens at the hub's cloud listener, saves them where only the container's user can read them
//! (`ignite_daemon::cloud`), and prints the ticket, read through the cloud listener.
//!
//! From then on the ticket commands in the container read through the cloud listener (see
//! `ticket::http::Hub::cloud`). Claiming the ticket and running `check`, `land` and `release`
//! in a cloud session need the daemon to run inside the command, which is not built yet, so
//! this says so instead of asking a daemon the container does not have.

use ignite_core::protocol::client::{Exit, Reply};
use ignite_daemon::cloud::{CloudDir, exchange};

use crate::args::TicketCommand;

/// `ignite start <ticket> --cloud-code <code> --cloud-hub <listener>`.
pub fn start(ticket: &str, code: &str, listener: &str) -> Reply {
    let env = |name: &str| std::env::var(name).ok();
    start_with(&CloudDir::from_env(env), ticket, code, listener, |id| {
        crate::ticket::run(&TicketCommand::Show {
            ids: vec![id.to_owned()],
            comments: true,
            history: false,
        })
    })
}

/// [`start`], saving in `dir` and reading the ticket with `show`.
pub fn start_with(
    dir: &CloudDir,
    ticket: &str,
    code: &str,
    listener: &str,
    show: impl FnOnce(&str) -> Reply,
) -> Reply {
    let session = match exchange(listener, code) {
        Ok(session) => session,
        Err(error) => return failed(&error),
    };
    // Saved even when the code was for another ticket: it is spent, and the hub accepts the
    // tokens for the ticket they were minted for only.
    if let Err(error) = dir.save(&session) {
        return failed(&error);
    }
    let granted = session.tokens.ticket.as_str();
    let saved = format!(
        "cloud    session {} saved its tokens in {}",
        session.tokens.session,
        dir.file().display()
    );
    if !granted.eq_ignore_ascii_case(ticket.trim()) {
        return Reply::text(
            Exit::Usage,
            format!(
                "{saved}\nfailed   the code was for ticket {granted}, not {ticket}\n\
                 next     ignite start {granted}"
            ),
        );
    }
    let shown = show(granted);
    let mut text = format!("{saved}\n{}", shown.text.trim_end());
    if shown.exit == Exit::Success {
        text.push_str(
            "\nguide    ignite guide cloud-worker   (read it before you change anything)",
        );
        text.push_str(
            "\nnote     claiming the ticket and running check, land and release in a cloud \
             session are not built yet",
        );
    }
    Reply {
        exit: shown.exit,
        text,
        json: shown.json,
        handle: None,
    }
}

fn failed(error: &ignite_core::traits::Error) -> Reply {
    let exit = match error {
        ignite_core::traits::Error::Unreachable(_) => Exit::Unreachable,
        _ => Exit::Usage,
    };
    Reply::text(exit, format!("failed   {error}"))
}

#[cfg(test)]
#[path = "cloud_tests.rs"]
mod tests;
