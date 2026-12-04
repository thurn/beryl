//! The Linux half of `proc`: listing a process group from `/proc`, and replacing the process
//! image with `exec`. Starting and ending groups is in `unix.rs`.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use super::unix::{find_program, group_id};
use crate::Native;

impl Native {
    /// The PIDs of every live process in the process group `group`, its leader included while it
    /// has not been reaped. A zombie, which has exited and waits only for its parent to reap it,
    /// is left out.
    pub fn group_members(&self, group: u64) -> io::Result<Vec<u32>> {
        let id = group_id(group)?;
        let mut members = Vec::new();
        for entry in std::fs::read_dir("/proc")? {
            let Some(pid) = entry?
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
            else {
                continue;
            };
            // The process may end between listing `/proc` and reading its file.
            let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
                continue;
            };
            if parse_stat(&stat).is_some_and(|(state, pgrp)| state != 'Z' && pgrp == id) {
                members.push(pid);
            }
        }
        Ok(members)
    }
}

/// The state letter and process group of a `/proc/<pid>/stat` line, which reads
/// `pid (comm) state ppid pgrp ...`. The command name may hold spaces and parentheses, so the
/// fields are counted from the last `)`.
fn parse_stat(stat: &str) -> Option<(char, libc::pid_t)> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let _parent = fields.next()?;
    Some((state, fields.next()?.parse().ok()?))
}

/// Replaces this process's image with `executable` run with `args`, keeping its process ID, its
/// environment and its working directory, as `exec` does. Returns only if it could not.
///
/// The new image keeps only standard input, output and error. Rust opens every file
/// close-on-exec and Linux creates an accepted socket close-on-exec in the one call, so a plain
/// `exec` would already lose them; the descriptors that something else opened without the flag
/// are closed here too, so that the new image is the same on both systems.
pub fn replace_image(executable: &Path, args: &[String]) -> io::Error {
    replace_image_keeping(executable, args, &[], &[])
}

/// Runs `program` with `args` in place of this process, as [`replace_image`] does, with the
/// variables named in `remove` taken out of its environment and the files in `keep` left open
/// in it, so that a lock held on one of them stays held by the new image. A `program` with no
/// `/` is looked for in the directories of `PATH`. Returns only if it could not.
pub fn become_program(
    program: &str,
    args: &[String],
    remove: &[&str],
    keep: &[&File],
) -> io::Error {
    let executable = match find_program(program) {
        Ok(executable) => executable,
        Err(error) => return error,
    };
    let fds: Vec<libc::c_int> = keep.iter().map(|file| file.as_raw_fd()).collect();
    for &fd in &fds {
        // Rust opens every file close-on-exec, so the flag is cleared to keep the descriptor.
        // SAFETY: `fd` is open, borrowed from a `File` that outlives this call; `F_SETFD` only
        // changes its descriptor flags.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, 0) } == -1 {
            return io::Error::last_os_error();
        }
    }
    replace_image_keeping(&executable, args, remove, &fds)
}

fn replace_image_keeping(
    executable: &Path,
    args: &[String],
    remove: &[&str],
    keep: &[libc::c_int],
) -> io::Error {
    let mut command = Command::new(executable);
    command.args(args);
    for name in remove {
        command.env_remove(name);
    }
    let mut kept = keep.to_vec();
    kept.sort_unstable();
    // SAFETY: with `exec`, the closure runs in this process just before the image is replaced.
    // It only calls `close_range` with integers and reads `kept`, which is built before the
    // call.
    unsafe {
        command.pre_exec(move || {
            // Everything from 3 up, in the gaps between the descriptors to keep, is marked
            // close-on-exec rather than closed. `exec` does not fork, so this runs in the
            // daemon itself: descriptors closed here would stay closed if the `exec` then
            // failed (as with `ETXTBSY` on a freshly copied executable), and the daemon, which
            // goes on serving, would abort on its first use of its listener. A kernel without
            // `close_range` or its flag (before 5.11) answers an error, and those descriptors
            // stay open, as with any `exec`.
            let mut next: libc::c_uint = 3;
            for fd in kept
                .iter()
                .filter_map(|&fd| libc::c_uint::try_from(fd).ok())
            {
                if fd > next {
                    close_range(next, fd - 1);
                }
                next = next.max(fd + 1);
            }
            close_range(next, libc::c_uint::MAX);
            Ok(())
        });
    }
    command.exec()
}

/// `CLOSE_RANGE_CLOEXEC` of `close_range(2)`: mark the range close-on-exec instead of closing it.
const CLOSE_RANGE_CLOEXEC: libc::c_uint = 4;

/// Marks the descriptors `first` through `last` close-on-exec, ignoring a failure.
fn close_range(first: libc::c_uint, last: libc::c_uint) {
    // SAFETY: `close_range` only takes integers and, with `CLOSE_RANGE_CLOEXEC`, closes
    // nothing; the descriptors to keep are excluded by the caller.
    unsafe { libc::syscall(libc::SYS_close_range, first, last, CLOSE_RANGE_CLOEXEC) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The command name is skipped even when it holds spaces and parentheses.
    #[test]
    fn a_stat_line_gives_its_state_and_group() {
        assert_eq!(parse_stat("42 (a b) c) S 1 77 77 0"), Some(('S', 77)));
        assert_eq!(parse_stat("42 (x"), None);
    }
}
