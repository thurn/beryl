//! The Unix half of `proc` that macOS and Linux share: a command starts as the leader of a new
//! process group, so every process it starts (unless one leaves the group on purpose with
//! `setsid`) can be signalled at once with the group's ID.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use super::{Group, Processes};
use crate::Native;

/// How long the group has to exit after `SIGTERM` before it gets `SIGKILL`.
const GRACE: Duration = Duration::from_secs(5);
/// How long to wait for killed processes to be reaped before giving up on watching them.
const KILLED: Duration = Duration::from_secs(5);
/// How often the group is checked while it exits.
const POLL: Duration = Duration::from_millis(20);

impl Processes for Native {
    fn spawn_group(&self, command: &mut Command) -> io::Result<Group> {
        // A process group ID of 0 makes the child the leader of a group whose ID is its PID.
        let child = command.process_group(0).spawn()?;
        let id = u64::from(child.id());
        Ok(Group { child, id })
    }

    fn end_group(&self, group: &mut Group) -> io::Result<()> {
        let id = group_id(group.id)?;
        if !signal_group(id, libc::SIGTERM)? {
            group.child.wait()?;
            return Ok(());
        }
        if !wait_until_empty(group, id, GRACE)? {
            signal_group(id, libc::SIGKILL)?;
            wait_until_empty(group, id, KILLED)?;
        }
        group.child.wait()?;
        Ok(())
    }

    fn detach(&self, command: &mut Command) {
        command.process_group(0);
    }
}

/// Reaps every child of this process that has exited, and returns how many there were.
pub(super) fn reap_exited_children() -> usize {
    let mut reaped = 0;
    loop {
        let mut status = 0;
        // SAFETY: `waitpid` writes only to `status`, which outlives the call.
        let pid = unsafe { libc::waitpid(-1, &raw mut status, libc::WNOHANG) };
        // 0: children remain but none has exited; -1 with ECHILD: no children at all.
        if pid <= 0 {
            return reaped;
        }
        reaped += 1;
    }
}

/// Reaps the child `pid` if it has exited. True once it is gone: reaped now, or no longer a
/// child of this process.
pub(super) fn reap_child(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return true;
    };
    let mut status = 0;
    // SAFETY: `waitpid` writes only to `status`, which outlives the call.
    let reaped = unsafe { libc::waitpid(pid, &raw mut status, libc::WNOHANG) };
    // 0: still running. -1 is ECHILD (not a child) or EINTR (try again later).
    reaped == pid || (reaped < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD))
}

/// The file `program` names: itself when it holds a `/`, otherwise the first executable file of
/// that name in a directory of `PATH`.
pub(super) fn find_program(program: &str) -> io::Result<PathBuf> {
    if program.contains('/') {
        return Ok(PathBuf::from(program));
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| {
            std::fs::metadata(candidate)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no program named {program} in PATH"),
            )
        })
}

pub(super) fn group_id(group: u64) -> io::Result<libc::pid_t> {
    libc::pid_t::try_from(group)
        .ok()
        .filter(|&id| id > 1)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a process group ID"))
}

/// Sends `signal` to every process in the group. Returns false if the group no longer exists.
fn signal_group(id: libc::pid_t, signal: libc::c_int) -> io::Result<bool> {
    // SAFETY: `killpg` only reads its integer arguments.
    if unsafe { libc::killpg(id, signal) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ESRCH) => Ok(false),
        // macOS answers EPERM when every process left in the group is a zombie.
        Some(libc::EPERM) => Ok(true),
        _ => Err(error),
    }
}

/// Reaps the leader if it has exited and waits up to `limit` for the group to empty.
/// Returns true once no process is left in it. A process killed or exited stays in the group
/// as a zombie until its parent reaps it: the leader's parent is this process, and launchd
/// reaps the descendants whose parents have gone.
fn wait_until_empty(group: &mut Group, id: libc::pid_t, limit: Duration) -> io::Result<bool> {
    let start = Instant::now();
    loop {
        group.child.try_wait()?;
        if !signal_group(id, 0)? {
            return Ok(true);
        }
        if start.elapsed() >= limit {
            return Ok(false);
        }
        thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    use std::path::Path;

    use super::*;

    fn alive(pid: libc::pid_t) -> bool {
        // SAFETY: signal 0 only checks that the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    #[test]
    fn ending_a_group_ends_its_grandchildren() {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "sleep 1000 & echo $!; sleep 1000 & echo $!; wait"])
            .stdout(Stdio::piped());
        let mut group = Native.spawn_group(&mut command).unwrap();
        assert_eq!(group.id, u64::from(group.child.id()));

        // The shell prints each grandchild's PID once it has started it.
        let mut lines = BufReader::new(group.child.stdout.take().unwrap()).lines();
        let grandchildren: Vec<libc::pid_t> = (0..2)
            .map(|_| lines.next().unwrap().unwrap().parse().unwrap())
            .collect();
        let members = Native.group_members(group.id).unwrap();
        for pid in &grandchildren {
            assert!(alive(*pid));
            assert!(members.contains(&(*pid as u32)), "{pid} not in {members:?}");
        }
        assert!(members.contains(&group.child.id()));

        Native.end_group(&mut group).unwrap();
        for pid in grandchildren {
            assert!(!alive(pid), "grandchild {pid} survived");
        }
        assert!(Native.group_members(group.id).unwrap().is_empty());
    }

    /// Set for the copy of this test binary that [`replacing_the_image_keeps_only_standard_io`]
    /// starts: its value is a descriptor the copy opens without close-on-exec.
    const REPLACED: &str = "IGNITE_OS_TEST_REPLACED";

    /// A replaced image keeps standard output, the environment and the working directory, and
    /// loses a descriptor that has no close-on-exec mark, which a plain `exec` would keep.
    #[test]
    fn replacing_the_image_keeps_only_standard_io() {
        let dir =
            ignite_core::test_files::temp_dir().join(format!("ign-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let expected = format!(
            "replaced 1 closed {}",
            crate::paths::canonicalize(&dir).unwrap().display()
        );
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "proc::unix::tests::replaced_image",
                "--nocapture",
            ])
            .env(REPLACED, "1")
            .current_dir(&dir)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let out = String::from_utf8_lossy(&output.stdout);
        // The test harness prints `test <name> ... ` without a newline before the test runs,
        // so the replaced image's line may follow that prefix on the same line.
        let line = out
            .lines()
            .find_map(|line| line.find("replaced 1 ").map(|start| &line[start..]));
        assert_eq!(line, Some(expected.as_str()), "{out}");
    }

    /// The other half of [`replacing_the_image_keeps_only_standard_io`]: does nothing unless
    /// that test started this binary.
    #[test]
    fn replaced_image() {
        if std::env::var_os(REPLACED).is_none() {
            return;
        }
        let mut fds = [0; 2];
        // SAFETY: `pipe` writes two descriptors into `fds`; neither is marked close-on-exec.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let fd = fds[0];
        let script = format!(
            "if [ -e /dev/fd/{fd} ]; then kept=kept; else kept=closed; fi; \
             echo \"replaced ${REPLACED} $kept $(pwd -P)\""
        );
        let error = crate::proc::replace_image(Path::new("/bin/sh"), &["-c".to_owned(), script]);
        panic!("not replaced: {error}");
    }

    #[test]
    fn ending_a_finished_group_succeeds() {
        let mut group = Native.spawn_group(&mut Command::new("true")).unwrap();
        group.child.wait().unwrap();
        Native.end_group(&mut group).unwrap();
    }
}
