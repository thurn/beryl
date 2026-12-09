//! The two halves of native crash capture on desktop platforms: the crash handler the app
//! attaches ([`Watch`]), and the monitor process that writes the dump ([`serve`]).

#[cfg(windows)]
mod windows;

use std::fs::File;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crash_handler::{CrashEventResult, CrashHandler, make_crash_event};
use minidumper::{Client, LoopAction, MinidumpBinary, Server, ServerHandler, SocketName};
use serde_json::json;

use super::{CONNECT_DEADLINE, MONITOR_FLAG, MonitorState, STATE_MESSAGE, captured, socket_path};
use crate::journal::{self, Journal, Level};
use crate::spool::Kind;
use crate::{Inner, Options, Telemetry, destination_on, lock};

/// How long the app waits for the monitor it started to accept its connection.
const CONNECT_WAIT: Duration = Duration::from_secs(5);

/// How often the monitor checks that its app is still there.
const WATCH_INTERVAL: Duration = Duration::from_millis(500);

/// Windows `CREATE_NO_WINDOW` process creation flag, so starting the monitor never flashes a
/// console window. Checked at compile time against `windows_sys` on Windows.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "used on Windows and in unit tests")
)]
const MONITOR_CREATION_FLAGS: u32 = 0x0800_0000;

/// Windows `STATUS_STACK_OVERFLOW` exception code. Checked at compile time against `windows_sys`
/// on Windows.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "used on Windows and in unit tests")
)]
const STACK_OVERFLOW_EXCEPTION: i32 = 0xC000_00FDu32.cast_signed();

/// Stack reserve requested via `SetThreadStackGuarantee` on Windows so the stack-overflow
/// exception handler has enough stack space to ask the monitor for a dump.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "used on Windows and in unit tests")
)]
const STACK_OVERFLOW_GUARANTEE_BYTES: u32 = 64 * 1024;

/// Whether a Windows exception code is handled by the dedicated stack-overflow filter rather than
/// falling through to the shared crash handler.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "used on Windows and in unit tests")
)]
const fn is_stack_overflow_exception(code: i32) -> bool {
    code == STACK_OVERFLOW_EXCEPTION
}

/// The app's side: the crash handler and its connection to the monitor. Dropping it detaches
/// the handler, closes the connection, and reaps the monitor and its socket, so a library swap
/// that unloads the client leaves no monitor behind in the host.
pub struct Watch {
    // The handlers detach before the connection closes and the monitor is stopped.
    #[cfg(windows)]
    _stack_overflow: Option<windows::StackOverflow>,
    _handler: CrashHandler,
    client: Arc<Client>,
    journal: Journal,
    _monitor: MonitorProcess,
}

struct MonitorProcess {
    child: Child,
    socket: PathBuf,
}

impl Drop for MonitorProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.socket);
    }
}

impl Watch {
    /// Tells the monitor what a dump written now carries and whether it may be written, after
    /// the consent, the install id or the common properties changed.
    pub fn update(&self, telemetry: &Telemetry) {
        if let Err(error) = send(&self.client, &telemetry.monitor_state()) {
            (self.journal)(
                Level::Warn,
                "the crash monitor could not be told of a change",
                json!({ "error": error }),
            );
        }
    }
}

impl Telemetry {
    /// Starts the monitor from `executable`, which must handle
    /// [`MONITOR_FLAG`](super::MONITOR_FLAG) first thing in `main`, and attaches a crash
    /// handler that has the monitor write the app's minidump when it faults. `args` follow
    /// the socket path in the child's command line. `None` when the
    /// consent forbids writing minidumps, when they have no destination, and when the monitor
    /// cannot be started or reached, which is journaled: the app then runs without.
    #[must_use]
    pub fn watch_native_crashes(
        &self,
        executable: &Path,
        args: &[&std::ffi::OsStr],
    ) -> Option<Watch> {
        let inner = &*self.inner;
        if !inner.consent.get().may_write(Kind::Minidump)
            || !destination_on(&inner.urls, Kind::Minidump)
        {
            return None;
        }
        match start(
            executable,
            args,
            &self.monitor_state(),
            Arc::clone(&inner.journal),
        ) {
            Ok(watch) => Some(watch),
            Err(error) => {
                (inner.journal)(
                    Level::Warn,
                    "the crash monitor did not start, so native crashes are not reported this run",
                    json!({ "error": error }),
                );
                None
            }
        }
    }
}

fn monitor_command(executable: &Path, socket: &Path, args: &[&std::ffi::OsStr]) -> Command {
    let mut command = Command::new(executable);
    command
        .arg(MONITOR_FLAG)
        .arg(socket)
        .args(args)
        .stdout(Stdio::null());
    #[cfg(not(windows))]
    command.stdin(Stdio::null());
    #[cfg(windows)]
    command
        .stdin(Stdio::piped())
        .creation_flags(MONITOR_CREATION_FLAGS);
    command
}

fn start(
    executable: &Path,
    args: &[&std::ffi::OsStr],
    state: &MonitorState,
    journal: Journal,
) -> Result<Watch, String> {
    let socket = socket_path();
    let child = monitor_command(executable, &socket, args)
        .spawn()
        .map_err(|error| format!("the monitor could not be started: {error}"))?;
    let mut monitor = MonitorProcess { child, socket };
    let client = Arc::new(connect(&monitor.socket, &mut monitor.child)?);
    send(&client, state)?;
    let handler = attach(Arc::clone(&client))?;
    Ok(Watch {
        #[cfg(windows)]
        _stack_overflow: windows::StackOverflow::attach(&client)
            .inspect_err(|error| {
                journal(
                    Level::Warn,
                    "the stack overflow filter could not be installed",
                    json!({ "error": error.to_string() }),
                );
            })
            .ok(),
        _handler: handler,
        client,
        journal,
        _monitor: monitor,
    })
}

/// Connects to the monitor at `socket`, waiting up to [`CONNECT_WAIT`] for it to listen.
fn connect(socket: &Path, monitor: &mut Child) -> Result<Client, String> {
    let started = Instant::now();
    loop {
        match Client::with_name(SocketName::Path(socket)) {
            Ok(client) => return Ok(client),
            Err(error) => {
                if let Ok(Some(status)) = monitor.try_wait() {
                    return Err(format!(
                        "the monitor exited ({status}) before it was reached"
                    ));
                }
                if started.elapsed() > CONNECT_WAIT {
                    return Err(format!("the monitor could not be reached: {error}"));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn send(client: &Client, state: &MonitorState) -> Result<(), String> {
    let message = serde_json::to_vec(state).map_err(|error| error.to_string())?;
    client
        .send_message(STATE_MESSAGE, message)
        .map_err(|error| error.to_string())
}

/// Attaches the crash handler: on a fault, an abort or a stack overflow it asks the monitor for
/// a dump, then lets the process end as it would have.
fn attach(client: Arc<Client>) -> Result<CrashHandler, String> {
    #[expect(
        unsafe_code,
        reason = "the callback runs in a crashed process; it only talks to the monitor"
    )]
    let event = unsafe {
        make_crash_event(move |context: &crash_handler::CrashContext| {
            // On macOS the dump request travels by a Mach port and the messages by the socket,
            // unsynchronized: the ping makes the monitor read the latest state first.
            #[cfg(target_os = "macos")]
            let _ = client.ping();
            CrashEventResult::Handled(client.request_dump(context).is_ok())
        })
    };
    CrashHandler::attach(event).map_err(|error| format!("the crash handler: {error}"))
}

/// Runs the monitor on `socket` until the app's dump is written, the app's connection closes,
/// or no app has connected within [`CONNECT_DEADLINE`]. `main` calls it when started with
/// [`MONITOR_FLAG`](super::MONITOR_FLAG).
///
/// # Errors
///
/// When the socket cannot be listened on or the server's loop fails.
pub fn serve(socket: &Path) -> Result<(), String> {
    let mut server = Server::with_name(SocketName::Path(socket))
        .map_err(|error| format!("the crash monitor could not listen: {error}"))?;
    let shutdown = Arc::new(AtomicBool::new(false));
    let monitor = Monitor {
        ready: Arc::new(AtomicBool::new(false)),
        state: Mutex::new(None),
        journal: journal::stderr(),
    };
    let ready = Arc::clone(&monitor.ready);
    let stop = Arc::clone(&shutdown);
    std::thread::spawn(move || watchdog(&ready, &stop));
    #[cfg(windows)]
    {
        use std::io::Read as _;

        // An abrupt exit can leave the socket's disconnect unreported. The app holds the
        // write end of our stdin pipe, so a read returns when the app goes away.
        let stop = Arc::clone(&shutdown);
        std::thread::spawn(move || {
            let _ = std::io::stdin().read(&mut [0]);
            stop.store(true, Ordering::Release);
        });
    }
    let ran = server.run(Box::new(monitor), &shutdown, None);
    let _ = std::fs::remove_file(socket);
    ran.map_err(|error| format!("the crash monitor failed: {error}"))
}

/// Stops the monitor when no app has sent its state within [`CONNECT_DEADLINE`], and on Unix
/// when the app that started it has gone, which the server's loop does not notice when the
/// app's dump could not be written.
fn watchdog(ready: &AtomicBool, stop: &AtomicBool) {
    let started = Instant::now();
    #[cfg(unix)]
    let parent = std::os::unix::process::parent_id();
    loop {
        std::thread::sleep(WATCH_INTERVAL);
        let late = !ready.load(Ordering::Acquire) && started.elapsed() >= CONNECT_DEADLINE;
        #[cfg(unix)]
        let orphaned = std::os::unix::process::parent_id() != parent;
        #[cfg(not(unix))]
        let orphaned = false;
        if late || orphaned {
            stop.store(true, Ordering::Release);
            return;
        }
    }
}

/// The monitor's handler: the app's latest state, and a spool to write the dump to.
struct Monitor {
    /// Whether the app has sent its state, after which its disconnection ends the monitor.
    ready: Arc<AtomicBool>,
    state: Mutex<Option<(MonitorState, Arc<Inner>)>>,
    journal: Journal,
}

impl Monitor {
    /// The file a dump is written to before it becomes an item.
    fn dump_path(state: &MonitorState) -> PathBuf {
        state
            .data
            .join("telemetry")
            .join(format!("minidump-{}.dmp", std::process::id()))
    }
}

impl ServerHandler for Monitor {
    fn create_minidump_file(&self) -> Result<(File, PathBuf), std::io::Error> {
        let held = lock(&self.state);
        let Some((state, inner)) = held.as_ref() else {
            return Err(std::io::Error::other("the app sent no state"));
        };
        if !state.consent().may_write(Kind::Minidump)
            || !destination_on(&inner.urls, Kind::Minidump)
        {
            return Err(std::io::Error::other("native crash collection is disabled"));
        }
        let path = Self::dump_path(state);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        Ok((File::create(&path)?, path))
    }

    fn on_minidump_created(&self, result: Result<MinidumpBinary, minidumper::Error>) -> LoopAction {
        let held = lock(&self.state);
        let written = match result {
            Ok(binary) => {
                let bytes = binary
                    .contents
                    .map_or_else(|| std::fs::read(&binary.path), Ok);
                drop(binary.file);
                let _ = std::fs::remove_file(&binary.path);
                bytes.map_err(|error| error.to_string()).and_then(|raw| {
                    captured(&raw).ok_or_else(|| "the minidump could not be sanitized".to_owned())
                })
            }
            Err(error) => {
                if let Some((state, _)) = held.as_ref() {
                    let _ = std::fs::remove_file(Self::dump_path(state));
                }
                Err(error.to_string())
            }
        };
        match (written, held.as_ref()) {
            (Ok(bytes), Some((state, inner))) => {
                inner.spool_crash(Kind::Minidump, &state.headers, &bytes);
            }
            (Err(error), _) => (self.journal)(
                Level::Warn,
                "the crashed app's minidump could not be written",
                json!({ "error": error }),
            ),
            (Ok(_), None) => {}
        }
        // The app is ending: there is nothing left to watch.
        LoopAction::Exit
    }

    fn on_message(&self, kind: u32, buffer: Vec<u8>) {
        if kind != STATE_MESSAGE {
            return;
        }
        let Ok(state) = serde_json::from_slice::<MonitorState>(&buffer) else {
            (self.journal)(
                Level::Warn,
                "the crash monitor received a state it could not read",
                serde_json::Value::Null,
            );
            return;
        };
        let mut held = lock(&self.state);
        let inner = match held.take() {
            Some((old, inner)) if old.data == state.data && old.sentry_dsn == state.sentry_dsn => {
                inner.consent.set(state.consent());
                inner
            }
            _ => {
                let options = Options {
                    journal: Arc::clone(&self.journal),
                    ..Options::default()
                };
                Inner::new(state.data.clone(), state.consent(), state.urls(), options)
            }
        };
        *held = Some((state, inner));
        self.ready.store(true, Ordering::Release);
    }

    fn on_client_disconnected(&self, clients: usize) -> LoopAction {
        if clients == 0 && self.ready.load(Ordering::Acquire) {
            LoopAction::Exit
        } else {
            LoopAction::Continue
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn stack_overflow_filter_matches_only_status_stack_overflow() {
        let access_violation = 0xC000_0005u32.cast_signed();
        assert!(is_stack_overflow_exception(STACK_OVERFLOW_EXCEPTION));
        assert!(!is_stack_overflow_exception(access_violation));
        assert!(!is_stack_overflow_exception(0));
        assert_eq!(STACK_OVERFLOW_GUARANTEE_BYTES, 64 * 1024);
    }

    #[test]
    fn monitor_command_preserves_paths_with_spaces_and_uses_no_window_flag() {
        assert_eq!(MONITOR_CREATION_FLAGS, 0x0800_0000);
        let executable = Path::new("C:\\Program Files\\Vellum\\Vellum Crash Test.exe");
        let socket = Path::new("C:\\Users\\Temp Folder\\vellum-crash-1.sock");
        let version = OsStr::new("C:\\Program Files\\Vellum\\seed");
        let command = monitor_command(executable, socket, &[version]);
        assert_eq!(command.get_program(), executable.as_os_str());
        let args: Vec<&OsStr> = command.get_args().collect();
        assert_eq!(
            args,
            [OsStr::new(MONITOR_FLAG), socket.as_os_str(), version]
        );
    }
}
