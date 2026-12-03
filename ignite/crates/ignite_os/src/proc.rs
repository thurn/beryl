//! Process groups (job objects on Windows): every process a command starts can be ended at once,
//! when its tree is removed, its ticket finishes or its lease expires.

use std::io;
use std::process::{Child, Command};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{become_program, replace_image};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{become_program, replace_image};
#[cfg(unix)]
mod unix;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(windows)]
pub use windows::become_program;

/// Raises the current process's scheduling priority to normal when it was started below normal
/// (such as from a Windows scheduled task without an explicit priority), so child build processes
/// inherit normal priority and are not starved onto efficiency cores. Does nothing on non-Windows
/// platforms or when the priority is already normal or higher.
pub fn raise_normal_priority() -> io::Result<()> {
    #[cfg(windows)]
    return windows::raise_normal_priority();
    #[cfg(not(windows))]
    return Ok(());
}

/// The exit code of every process that Ignite ends on Windows, where a process ended from
/// outside still exits with a code: `STATUS_CONTROL_C_EXIT`, the code of a console process
/// ended by Ctrl+C. Ignite reads it as macOS's "ended by a signal", with no exit code.
#[cfg(windows)]
pub const ENDED_EXIT_CODE: u32 = 0xC000_013A;

/// Whether `program` names a file this process could start: itself when it holds a path
/// separator, otherwise a file of that name in a directory of `PATH` (on Windows, also with each
/// extension of `PATHEXT`, as `claude.exe` or `codex.cmd`).
pub fn program_installed(program: &str) -> bool {
    let named = std::path::Path::new(program);
    if named.components().count() > 1 {
        return named.is_file();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    #[cfg(windows)]
    let extensions: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".EXE;.CMD;.BAT".to_owned())
        .split(';')
        .filter(|ext| !ext.is_empty())
        .map(str::to_owned)
        .collect();
    #[cfg(not(windows))]
    let extensions: Vec<String> = Vec::new();
    std::env::split_paths(&path).any(|dir| {
        dir.join(program).is_file()
            || extensions
                .iter()
                .any(|ext| dir.join(format!("{program}{ext}")).is_file())
    })
}

/// A started command and the group that holds its descendants.
#[derive(Debug)]
pub struct Group {
    pub child: Child,
    /// The process group ID (macOS) or the number in the job object's name (Windows). Both are
    /// the leader's process ID.
    pub id: u64,
}

pub trait Processes {
    /// Starts `command` as the leader of a new group.
    fn spawn_group(&self, command: &mut Command) -> io::Result<Group>;
    /// Ends every process in the group.
    fn end_group(&self, group: &mut Group) -> io::Result<()>;
    /// Makes `command` start apart from this process, so that ending this process with its
    /// process group (macOS) or its console (Windows) leaves the command running.
    fn detach(&self, command: &mut Command);
}
