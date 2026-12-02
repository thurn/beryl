//! The macOS half of `proc`: listing a process group with `proc_listpgrppids`, and replacing the
//! process image with `posix_spawn`. Starting and ending groups is in `unix.rs`.

use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::unix::{find_program, group_id};
use crate::Native;

impl Native {
    /// The PIDs of every process in the process group `group`, its leader included while it
    /// has not been reaped.
    pub fn group_members(&self, group: u64) -> io::Result<Vec<u32>> {
        let id = group_id(group)?;
        let mut capacity = 64;
        loop {
            let mut pids: Vec<libc::pid_t> = vec![0; capacity];
            let bytes = libc::c_int::try_from(capacity * size_of::<libc::pid_t>())
                .map_err(|_| io::Error::other("process group too large to list"))?;
            // SAFETY: `pids` is a writable buffer of `bytes` bytes; the call writes at most that.
            let count = unsafe { libc::proc_listpgrppids(id, pids.as_mut_ptr().cast(), bytes) };
            if count < 0 {
                return Err(io::Error::last_os_error());
            }
            let count = count as usize;
            // A full buffer may have been cut short, so list again with more room.
            if count < capacity {
                pids.truncate(count);
                return Ok(pids
                    .into_iter()
                    .filter(|&pid| pid > 0)
                    .map(|pid| pid as u32)
                    .collect());
            }
            capacity *= 2;
        }
    }
}

unsafe extern "C" {
    /// Marks `fd` to be kept by the new image even under `POSIX_SPAWN_CLOEXEC_DEFAULT`. In
    /// macOS's libSystem since 10.7; the `libc` crate does not declare it.
    fn posix_spawn_file_actions_addinherit_np(
        actions: *mut libc::posix_spawn_file_actions_t,
        fd: libc::c_int,
    ) -> libc::c_int;
}

/// Replaces this process's image with `executable` run with `args`, keeping its process ID, its
/// environment and its working directory, as `exec` does. Returns only if it could not.
///
/// Unlike `exec`, the new image keeps only standard input, output and error. macOS creates a
/// socket, such as one `accept` returns, and marks it close-on-exec in two steps, so a plain
/// `exec` on one thread while another thread accepts a connection can carry that connection
/// into the new image. Nothing there knows of it, so it is never answered and never closed, and
/// the client waits on it for ever. `posix_spawn` with `POSIX_SPAWN_SETEXEC` replaces the
/// image, and `POSIX_SPAWN_CLOEXEC_DEFAULT` closes every descriptor not named to be kept, in the
/// one call. As `std::process::Command` does for a child, the new image starts with no signal
/// blocked and with `SIGPIPE` at its default action.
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
        // Rust opens every file close-on-exec, and `posix_spawn` refuses to keep such a
        // descriptor with `EBADF`, so the flag is cleared first.
        // SAFETY: `fd` is open, borrowed from a `File` that outlives this call; `F_SETFD` only
        // changes its descriptor flags.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, 0) } == -1 {
            return io::Error::last_os_error();
        }
    }
    replace_image_keeping(&executable, args, remove, &fds)
}

/// [`replace_image`], leaving out the variables in `remove` and keeping the descriptors in
/// `keep` open besides standard input, output and error.
fn replace_image_keeping(
    executable: &Path,
    args: &[String],
    remove: &[&str],
    keep: &[libc::c_int],
) -> io::Error {
    let invalid = |_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL byte in an argument");
    let c_string = |text: &OsStr| CString::new(text.as_bytes()).map_err(invalid);
    let built = (|| -> io::Result<(CString, Vec<CString>, Vec<CString>)> {
        let program = c_string(executable.as_os_str())?;
        let mut arguments = vec![program.clone()];
        for arg in args {
            arguments.push(c_string(OsStr::new(arg))?);
        }
        let mut variables = Vec::new();
        for (name, value) in std::env::vars_os() {
            if remove.iter().any(|removed| name == OsStr::new(removed)) {
                continue;
            }
            let mut pair = name.into_encoded_bytes();
            pair.push(b'=');
            pair.extend(value.into_encoded_bytes());
            variables.push(CString::new(pair).map_err(invalid)?);
        }
        Ok((program, arguments, variables))
    })();
    let (program, arguments, variables) = match built {
        Ok(built) => built,
        Err(error) => return error,
    };
    let pointers = |strings: &[CString]| -> Vec<*mut libc::c_char> {
        strings
            .iter()
            .map(|s| s.as_ptr().cast_mut())
            .chain(std::iter::once(std::ptr::null_mut()))
            .collect()
    };
    let (argument_pointers, variable_pointers) = (pointers(&arguments), pointers(&variables));
    let check = |code: libc::c_int| match code {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code)),
    };
    // SAFETY: every pointer passed points into `program`, `arguments`, `variables` or the
    // attributes and actions initialised here, all of which live until the end of the block;
    // both pointer lists end with a null pointer. The attributes and actions are destroyed only
    // after `posix_spawn`, which with `POSIX_SPAWN_SETEXEC` does not return when it succeeds.
    unsafe {
        let mut attributes: libc::posix_spawnattr_t = std::ptr::null_mut();
        if let Err(error) = check(libc::posix_spawnattr_init(&raw mut attributes)) {
            return error;
        }
        let mut actions: libc::posix_spawn_file_actions_t = std::ptr::null_mut();
        if let Err(error) = check(libc::posix_spawn_file_actions_init(&raw mut actions)) {
            libc::posix_spawnattr_destroy(&raw mut attributes);
            return error;
        }
        let mut none: libc::sigset_t = 0;
        libc::sigemptyset(&raw mut none);
        let mut pipe: libc::sigset_t = 0;
        libc::sigemptyset(&raw mut pipe);
        libc::sigaddset(&raw mut pipe, libc::SIGPIPE);
        let flags = libc::POSIX_SPAWN_SETEXEC
            | libc::POSIX_SPAWN_CLOEXEC_DEFAULT
            | libc::POSIX_SPAWN_SETSIGMASK
            | libc::POSIX_SPAWN_SETSIGDEF;
        let prepared = check(libc::posix_spawnattr_setflags(
            &raw mut attributes,
            // The flags all fit in the `short` the call takes.
            flags as libc::c_short,
        ))
        .and_then(|()| {
            check(libc::posix_spawnattr_setsigmask(
                &raw mut attributes,
                &raw const none,
            ))
        })
        .and_then(|()| {
            check(libc::posix_spawnattr_setsigdefault(
                &raw mut attributes,
                &raw const pipe,
            ))
        })
        .and_then(|()| {
            (0..=2).chain(keep.iter().copied()).try_for_each(|fd| {
                check(posix_spawn_file_actions_addinherit_np(&raw mut actions, fd))
            })
        });
        let error = if let Err(error) = prepared {
            error
        } else {
            let code = libc::posix_spawn(
                std::ptr::null_mut(),
                program.as_ptr(),
                &raw const actions,
                &raw const attributes,
                argument_pointers.as_ptr(),
                variable_pointers.as_ptr(),
            );
            io::Error::from_raw_os_error(code)
        };
        libc::posix_spawn_file_actions_destroy(&raw mut actions);
        libc::posix_spawnattr_destroy(&raw mut attributes);
        error
    }
}
