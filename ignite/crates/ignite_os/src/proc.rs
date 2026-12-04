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

/// Reaps every child of this process that has exited, and returns how many there were. Only a
/// process that holds no `Child` it still means to wait for may call this: a child it reaps here
/// is gone when that `Child` waits. Windows keeps no exited children, so there it does nothing.
pub fn reap_exited_children() -> usize {
    #[cfg(unix)]
    return unix::reap_exited_children();
    #[cfg(windows)]
    return 0;
}

/// Reaps this process's child `pid` if it has exited, for a child that no `Child` holds. True
/// once the child is gone: reaped now, or not a child of this process at all. Windows keeps no
/// exited children, so there it is always true.
pub fn reap_child(pid: u32) -> bool {
    #[cfg(unix)]
    return unix::reap_child(pid);
    #[cfg(windows)]
    {
        let _ = pid;
        true
    }
}

/// The exit code of every process that Ignite ends on Windows, where a process ended from
/// outside still exits with a code: `STATUS_CONTROL_C_EXIT`, the code of a console process
/// ended by Ctrl+C. Ignite reads it as macOS's "ended by a signal", with no exit code.
#[cfg(windows)]
pub const ENDED_EXIT_CODE: u32 = 0xC000_013A;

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
