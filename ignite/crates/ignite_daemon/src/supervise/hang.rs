//! The supervisor's watchdog ends commands at their hang limit and lists the processes left
//! in their group. For checks, the time limit measures how long the output log has been idle.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use ignite_os::Native;

/// A supervisor setting in the command spec's environment, removed before spawning the child.
/// Carrying it with the environment lets older daemons keep the original wall-time limit.
pub(crate) const HANG_ON_OUTPUT_IDLE: &str = "IGNITE_HANG_ON_OUTPUT_IDLE";

/// How often to check whether the command added anything to its output log.
const OUTPUT_SAMPLE_EVERY: Duration = Duration::from_secs(1);

/// The line Cargo prints, and then nothing, while another Cargo command holds the package cache
/// or the build directory it needs.
const CARGO_LOCK_WAIT: &str = "Blocking waiting for file lock";

/// How long a command whose output ends in [`CARGO_LOCK_WAIT`] may stay silent. The holder of
/// the lock is another command with a hang limit of its own, so waiting for it is not a hang. On
/// 2026-12-03 a cloud container's listing of one family's tests waited 900 s for the build
/// directory while another product built on its 4 cores, and was ended as hung. A real
/// deadlock between two Cargo commands still ends at this cap.
const CARGO_LOCK_WAIT_LIMIT: Duration = Duration::from_hours(2);

/// How long a hung command has to exit after `SIGTERM` before its group gets `SIGKILL`.
const HANG_GRACE: Duration = Duration::from_secs(5);

/// Ends a command's group once it reaches its hang limit.
pub(super) struct Watchdog {
    /// Dropped once the command has exited.
    exited: mpsc::Sender<()>,
    thread: thread::JoinHandle<bool>,
}

impl Watchdog {
    /// Watches the group and ends it after the limit, measured from startup or, when
    /// `output_idle` is set, since the log last grew.
    pub(super) fn start(
        group: u64,
        limit_s: u64,
        mut output: File,
        path: PathBuf,
        output_idle: bool,
    ) -> Self {
        let (exited, watched) = mpsc::channel::<()>();
        let thread = thread::spawn(move || {
            let limit = Duration::from_secs(limit_s);
            let wait_for_exit = |duration| {
                !matches!(
                    watched.recv_timeout(duration),
                    Err(mpsc::RecvTimeoutError::Timeout)
                )
            };
            let hung = if output_idle {
                let began = Instant::now();
                output_stalled(
                    limit,
                    wait_for_exit,
                    || began.elapsed(),
                    || output.metadata().map(|metadata| metadata.len()),
                    || waits_on_cargo_lock(&path),
                )
            } else {
                !wait_for_exit(limit)
            };
            if !hung {
                return false;
            }
            let reason = if output_idle {
                "no new output"
            } else {
                "still running"
            };
            let _ = writeln!(
                output,
                "\nignite: hung: {reason} after its hang limit of {limit_s} s; ending \
                 these processes:\n{}",
                group_processes(group)
            );
            let _ = signal_group(group, "TERM");
            // Whatever ignored `SIGTERM` is killed, whether or not the leader has exited.
            let _ = watched.recv_timeout(HANG_GRACE);
            let _ = signal_group(group, "KILL");
            true
        });
        Self { exited, thread }
    }

    /// Stops watching an exited command; true if it was ended for hanging.
    pub(super) fn finish(self) -> bool {
        drop(self.exited);
        self.thread.join().unwrap_or(false)
    }
}

/// Waits for the command to exit or spend a full limit without writing to the log. The log is
/// written through the child's inherited handles, so only its length needs to be sampled. A log
/// that ends waiting for a Cargo lock (`lock_wait`) gets more time, up to
/// [`CARGO_LOCK_WAIT_LIMIT`] since it last grew.
fn output_stalled(
    limit: Duration,
    mut wait_for_exit: impl FnMut(Duration) -> bool,
    elapsed: impl Fn() -> Duration,
    mut output_len: impl FnMut() -> io::Result<u64>,
    mut lock_wait: impl FnMut() -> bool,
) -> bool {
    let mut deadline = limit;
    let mut last_len = 0;
    let mut grew_at = Duration::ZERO;
    loop {
        let remaining = deadline.saturating_sub(elapsed());
        if wait_for_exit(remaining.min(OUTPUT_SAMPLE_EVERY)) {
            return false;
        }
        let sampled_len = output_len();
        let now = elapsed();
        if let Ok(len) = sampled_len
            && len > last_len
        {
            last_len = len;
            grew_at = now;
            deadline = now.saturating_add(limit);
        }
        if now >= deadline && now.saturating_sub(grew_at) < CARGO_LOCK_WAIT_LIMIT && lock_wait() {
            deadline = now.saturating_add(OUTPUT_SAMPLE_EVERY);
        }
        if now >= deadline {
            // The leader may have exited while we read the log.
            return !wait_for_exit(Duration::ZERO);
        }
    }
}

/// Whether the last line of the log at `path` is Cargo waiting for a lock. Only the log's end is
/// read; a log that cannot be read is not waiting.
fn waits_on_cargo_lock(path: &Path) -> bool {
    const TAIL: u64 = 512;
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let len = file.metadata().map_or(0, |metadata| metadata.len());
    if file
        .seek(SeekFrom::Start(len.saturating_sub(TAIL)))
        .is_err()
    {
        return false;
    }
    let mut tail = Vec::new();
    if file.read_to_end(&mut tail).is_err() {
        return false;
    }
    String::from_utf8_lossy(&tail)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| line.contains(CARGO_LOCK_WAIT))
}

/// The processes in the group, one `<pid> <command>` per line. Windows reports the executable
/// path when the process can still be queried.
fn group_processes(group: u64) -> String {
    let pids = match Native.group_members(group) {
        Ok(pids) if !pids.is_empty() => pids,
        Ok(_) => return "(none)".to_owned(),
        Err(error) => return format!("(cannot list them: {error})"),
    };
    describe(&pids)
}

#[cfg(unix)]
fn describe(pids: &[u32]) -> String {
    let pids: Vec<String> = pids.iter().map(u32::to_string).collect();
    Command::new("/bin/ps")
        .args(["-o", "pid=,command=", "-p", &pids.join(",")])
        .output()
        .map_or_else(
            |error| format!("(cannot list them: {error})"),
            |out| String::from_utf8_lossy(&out.stdout).into_owned(),
        )
}

#[cfg(windows)]
fn describe(pids: &[u32]) -> String {
    pids.iter()
        .map(|&pid| match Native.process_image(pid) {
            Some(image) => format!("{pid} {}", image.display()),
            None => format!("{pid} (image unavailable)"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Sends `SIGTERM` or `SIGKILL` (`signal` is `TERM` or `KILL`) to every process in the group.
#[cfg(unix)]
pub(super) fn signal_group(group: u64, signal: &str) -> io::Result<()> {
    Command::new("/bin/kill")
        .args([&format!("-{signal}"), "--", &format!("-{group}")])
        .stderr(Stdio::null())
        .status()?;
    Ok(())
}

/// Ends every process in the group's job object. Windows has no request to exit that every
/// process answers, so `TERM` ends the processes at once, as `KILL` does.
#[cfg(windows)]
pub(super) fn signal_group(group: u64, _signal: &str) -> io::Result<()> {
    Native.end_group_id(group)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_hang_report_names_the_executable_and_keeps_unavailable_pids() {
        let pid = std::process::id();
        let executable = std::env::current_exe().unwrap();
        let image = executable.file_name().unwrap().to_string_lossy();
        let report = describe(&[pid, 0]);
        let (running, unavailable) = report.split_once('\n').unwrap();
        assert!(running.starts_with(&format!("{pid} ")), "{report}");
        assert!(running.ends_with(image.as_ref()), "{report}");
        assert_eq!(unavailable, "0 (image unavailable)");
    }

    /// The child writes a byte per entry in `writes` and exits at `exit_at`. All times
    /// are in seconds, and only the watchdog's waits advance the clock.
    fn observe(writes: &[u64], exit_at: u64) -> (bool, Duration) {
        observe_waiting(writes, exit_at, false)
    }

    /// [`observe`], with the log ending in Cargo's lock wait when `locked` is set.
    fn observe_waiting(writes: &[u64], exit_at: u64, locked: bool) -> (bool, Duration) {
        let clock = Cell::new(Duration::ZERO);
        let exit_at = Duration::from_secs(exit_at);
        let hung = output_stalled(
            Duration::from_secs(5),
            |wait| {
                clock.set((clock.get() + wait).min(exit_at));
                clock.get() == exit_at
            },
            || clock.get(),
            || {
                Ok(writes
                    .iter()
                    .filter(|&&time| Duration::from_secs(time) <= clock.get())
                    .count() as u64)
            },
            || locked,
        );
        (hung, clock.get())
    }

    #[test]
    fn a_check_that_keeps_writing_can_exit_after_its_hang_limit() {
        assert_eq!(observe(&[4, 8, 12], 15), (false, Duration::from_secs(15)));
    }

    #[test]
    fn a_check_that_stops_writing_hits_its_hang_limit_after_the_last_progress() {
        assert_eq!(observe(&[4, 8, 12], 30), (true, Duration::from_secs(17)));
        assert_eq!(observe(&[], 30), (true, Duration::from_secs(5)));
    }

    #[test]
    fn a_command_waiting_for_a_cargo_lock_is_not_hung_until_the_lock_cap() {
        // It exits at 100 s, long past the 5 s limit, while its log says it waits for a lock.
        assert_eq!(
            observe_waiting(&[4], 100, true),
            (false, Duration::from_secs(100))
        );
        // A lock wait that never ends is ended at the cap after the last output.
        let cap = CARGO_LOCK_WAIT_LIMIT.as_secs();
        let (hung, at) = observe_waiting(&[4], cap * 2, true);
        assert!(hung);
        assert!(
            at >= Duration::from_secs(4 + cap) && at <= Duration::from_secs(4 + cap + 2),
            "{at:?}"
        );
    }

    #[test]
    fn only_a_log_ending_in_the_lock_line_waits_for_a_lock() {
        let dir =
            ignite_core::test_files::temp_dir().join(format!("ignite-hang-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("output.log");
        std::fs::write(
            &log,
            "   Compiling a\n    Blocking waiting for file lock on build directory\n",
        )
        .unwrap();
        assert!(waits_on_cargo_lock(&log));
        std::fs::write(
            &log,
            "    Blocking waiting for file lock on build directory\n   Compiling a\n",
        )
        .unwrap();
        assert!(!waits_on_cargo_lock(&log));
        assert!(!waits_on_cargo_lock(&dir.join("missing.log")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
