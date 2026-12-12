//! A cloud session's commands. The first, `ignite start <ticket> --cloud-code <code>
//! --cloud-hub <address>`, trades the one-time code from the session's prompt for the session's
//! tokens at the hub's cloud listener, saves them where only the container's user can read them
//! (`ignite_daemon::cloud`), and claims the ticket.
//!
//! From then on the ticket commands in the container read through the cloud listener (see
//! `ticket::http::Hub::cloud`), and every verb that goes to a daemon goes to one this command
//! starts inside its own process ([`send`]): the container has no login service and no daemon
//! of its own. A second command while the first runs sends its verb to the first's daemon.
//! The owner waits for all admitted requests to reply before it exits, so the compiler wrapper
//! can still reach the daemon after the owner's own verb ends.

use std::path::PathBuf;

use ignite_core::ids::SessionId;
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::cloud::{CloudProvider, CloudSessionFile};
use ignite_daemon::cloud::{CloudDir, exchange};
use ignite_os::ipc::Ipc as _;

/// How long a command waits for its verb: the work token's longest life.
const CLOUD_WAIT_S: u32 = 24 * 60 * 60;

/// The cloud session saved in this container, or `None` outside a cloud session. A saved file
/// that cannot be read is an error, so a broken session never falls back to a daemon or the
/// hub's private API.
pub fn session() -> std::result::Result<Option<CloudSessionFile>, Reply> {
    let env = |name: &str| std::env::var(name).ok();
    CloudDir::from_env(env)
        .load()
        .map_err(|error| failed(&error))
}

/// The provider of the cloud session saved in this container: Claude's when none is saved or
/// the saved one cannot be read.
pub fn provider() -> CloudProvider {
    match session() {
        Ok(Some(session)) => CloudProvider::of(&session.tokens.session),
        _ => CloudProvider::Claude,
    }
}

/// `ignite start <ticket> --cloud-code <code> --cloud-hub <listener>`.
pub fn start(ticket: &str, code: &str, listener: &str, cwd: PathBuf) -> Reply {
    let env = |name: &str| std::env::var(name).ok();
    if let Some(reply) = crate::cloud_version::run_newest(&cwd) {
        return reply;
    }
    start_with(&CloudDir::from_env(env), ticket, code, listener, |id| {
        let session = match session() {
            Ok(Some(session)) => session,
            Ok(None) => return Reply::text(Exit::Usage, "failed   the session was not saved"),
            Err(reply) => return reply,
        };
        let request = Request {
            verb: "start".to_owned(),
            args: vec![id.to_owned()],
            cwd,
            session: None,
            wait_s: CLOUD_WAIT_S,
            pid: Some(std::process::id()),
        };
        send(&session, request, false, false)
    })
}

/// What a cloud session is told before a verb that takes minutes or hours. A Claude session
/// runs the verb in the background and is woken by its result. A Codex Cloud thread's shell
/// stays attached to it, and ending the turn would end the verb.
pub(crate) fn wake_notice(verb: &str, provider: CloudProvider) -> Option<String> {
    matches!(verb, "check" | "land" | "test").then(|| match provider {
        CloudProvider::Claude => format!(
            "cloud    Running ignite {verb}; the result will wake this session — end your turn now (no Monitor or sleep)."
        ),
        CloudProvider::Codex => format!(
            "cloud    Running ignite {verb}. Wait for it to exit in this turn. Ending the turn ends it.\n\
             cloud    Keep waiting after two hours from turn start while this attached verb reports progress.\n\
             cloud    The shell invocation has its own two-hour timeout. If the shell tool \
             returns while the verb runs, keep reading the same command.\n\
             cloud    Other commands have a two-hour allowance from turn start. \
             The work token expires 24 hours after claim."
        ),
    })
}

/// Why a long verb whose output goes to a pipe is refused in a cloud session, or `None` to run
/// it. A cloud worker on 2026-12-04 ran `ignite land ... 2>&1 | tail -15`, and `tail` held back
/// every step for the hour the landing ran, so the worker saw an empty output file and could not
/// tell a working landing from a stuck one. The cloud-worker guide already said never to pipe
/// these verbs. Refused at once, the verb ends before the filter waits on it, so the refusal
/// itself reaches the worker. `--json` output is meant for another program and is left alone.
/// A Codex Cloud thread is never refused: its shell tool may itself read a command's output
/// through a pipe, and it waits on the attached command, whose whole output it sees at the end.
pub(crate) fn piped_refusal(
    verb: &str,
    piped: bool,
    json: bool,
    provider: CloudProvider,
) -> Option<Reply> {
    let long = wake_notice(verb, provider).is_some();
    (piped && !json && long && provider == CloudProvider::Claude).then(|| {
        Reply::text(
            Exit::Usage,
            format!(
                "refused  ignite {verb} in a cloud session prints each step as it happens, and a \
                 pipe (such as `| tail` or `| head`) holds them all back until it ends\n\
                 next     run `ignite {verb}` with no pipe, as a background command, and end your \
                 turn: the result wakes you"
            ),
        )
    })
}

/// The refusal of a command that a cloud session cannot run ([`ignite_core::cloud_refused`]),
/// or `None` outside a cloud session or for a command it may run. `raw` is the command line,
/// the program's name first. Refused here, the worker is told what to do instead, where the
/// command would otherwise fail later with only "not available in a cloud session" or "unknown
/// verb".
pub(crate) fn refused(raw: &[String]) -> Option<Reply> {
    let session = session().ok().flatten()?;
    let args: Vec<&str> = raw.iter().skip(1).map(String::as_str).collect();
    let command = ignite_core::cloud_refused::refused(&args, &session.tokens.ticket)?;
    Some(refused_reply(&command))
}

fn refused_reply(command: &str) -> Reply {
    let capability = ignite_core::cloud_refused::HUB_CAPABILITY;
    Reply::text(
        Exit::Usage,
        format!(
            "refused  {command} needs the hub's private listener, which a cloud session cannot \
             reach\n\
             next     if your ticket's work needs it, run `ignite release --needs {capability}` \
             so that a fleet machine takes the ticket"
        ),
    )
}

/// Whether this process's standard output is a pipe rather than a file or a terminal.
#[cfg(target_os = "linux")]
fn stdout_is_pipe() -> bool {
    use std::os::fd::AsFd as _;
    use std::os::unix::fs::FileTypeExt as _;
    std::io::stdout()
        .as_fd()
        .try_clone_to_owned()
        .map(std::fs::File::from)
        .and_then(|file| file.metadata())
        .is_ok_and(|metadata| metadata.file_type().is_fifo())
}

/// Cloud sessions run on Linux only; elsewhere nothing is refused.
#[cfg(not(target_os = "linux"))]
fn stdout_is_pipe() -> bool {
    false
}

/// Sends `request` to the session's daemon: the one another command in the container serves,
/// or else one started in this process that serves any admitted requests before it exits.
/// The call waits for the verb to end. It uses the saved session ID except for verbs in
/// [`crate::client::UNRECORDED_VERBS`], which take the ID as an argument so they never replace
/// the session's running command record.
pub fn send(
    session: &CloudSessionFile,
    mut request: Request,
    show_steps: bool,
    json: bool,
) -> Reply {
    let provider = CloudProvider::of(&session.tokens.session);
    if let Some(refused) = piped_refusal(&request.verb, stdout_is_pipe(), json, provider) {
        return refused;
    }
    let socket = ignite_daemon::server::default_socket();
    let listener = match ignite_os::Native.listen(&socket.to_string_lossy()) {
        Ok(listener) => Some(listener),
        // Another command of the session serves the socket.
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => None,
        Err(error) => {
            return Reply::text(
                Exit::Usage,
                format!("failed   cannot serve {}: {error}", socket.display()),
            );
        }
    };
    match SessionId::new(session.tokens.session.as_str()) {
        Ok(_) if crate::client::UNRECORDED_VERBS.contains(&request.verb.as_str()) => {
            request.session = None;
        }
        Ok(id) => request.session = Some(id),
        Err(error) => return Reply::text(Exit::Usage, format!("failed   {error}")),
    }
    request.wait_s = CLOUD_WAIT_S;
    let command = || {
        if !json && let Some(notice) = wake_notice(&request.verb, provider) {
            use std::io::Write as _;
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{notice}");
            let _ = out.flush();
        }
        crate::client::send_cloud(&request, show_steps)
    };
    let Some(listener) = listener else {
        return command();
    };
    let daemon = match start_daemon(session, &request.cwd) {
        Ok(daemon) => daemon,
        Err(error) => return failed(&error),
    };
    ignite_daemon::server::serve_cloud(daemon.server, &socket.to_string_lossy(), listener, command)
}

/// The session's daemon for the checkout that holds `cwd`.
fn start_daemon(
    session: &CloudSessionFile,
    cwd: &std::path::Path,
) -> ignite_core::traits::Result<ignite_daemon::main::CloudDaemon> {
    let (file, _) = crate::ticket::http::find_config(cwd)
        .map_err(|failure| ignite_core::traits::Error::Invalid(failure.into_reply().text))?;
    let checkout = file
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let repo = ignite_daemon::update::main_checkout(&checkout);
    let ignite = std::env::current_exe()
        .and_then(ignite_os::paths::canonicalize)
        .unwrap_or_default();
    let version = ignite_daemon::update::ExecutableStore::version_of(&ignite)
        .map_or_else(|| "unknown".to_owned(), |commit| commit.to_string());
    let options = ignite_daemon::main::cloud_options(repo, ignite, version);
    ignite_daemon::main::Daemon::start_cloud(options, session)
}

/// [`start`], saving in `dir` and then claiming the ticket with `claim`.
pub fn start_with(
    dir: &CloudDir,
    ticket: &str,
    code: &str,
    listener: &str,
    claim: impl FnOnce(&str) -> Reply,
) -> Reply {
    let (session, verb) = match exchange(listener, code) {
        Ok(session) => {
            // Saved even when the code was for another ticket: it is spent, and the hub
            // accepts the tokens for the ticket they were minted for only.
            if let Err(error) = dir.save(&session) {
                return failed(&error);
            }
            (session, "saved its tokens in")
        }
        // The code trades once, and an earlier start that failed after trading it, such as
        // one whose tree could not be leased, has already saved the tokens. A retry for the
        // same ticket uses those, so the session can recover without a new code.
        Err(error @ ignite_core::traits::Error::Invalid(_)) => match dir.load() {
            Ok(Some(saved))
                if saved
                    .tokens
                    .ticket
                    .as_str()
                    .eq_ignore_ascii_case(ticket.trim()) =>
            {
                (saved, "uses the tokens an earlier start saved in")
            }
            _ => return failed(&error),
        },
        Err(error) => return failed(&error),
    };
    let granted = session.tokens.ticket.as_str();
    let saved = format!(
        "cloud    session {} {verb} {}",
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
    let claimed = claim(granted);
    // The cloud worker's rules come before the brief rather than as a pointer after it. A
    // brief runs to tens of kilobytes, which the session's shell keeps in a file and shows only
    // the start of, and a worker that never read the rules ran `ignite land` in the
    // foreground, where the shell stopped it at 30 minutes.
    let text = match ignite_core::guide::topic("cloud-worker") {
        Some(guide) if claimed.exit == Exit::Success => format!(
            "{saved}\n\n{}\n{}",
            ignite_core::guide::text_for(guide, CloudProvider::of(&session.tokens.session))
                .trim_end(),
            claimed.text.trim_end()
        ),
        _ => format!("{saved}\n{}", claimed.text.trim_end()),
    };
    Reply {
        exit: claimed.exit,
        text,
        json: claimed.json,
        handle: claimed.handle,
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
