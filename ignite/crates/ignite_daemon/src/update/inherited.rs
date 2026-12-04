//! Reaping the children a previous daemon image started.
//!
//! On macOS and Linux the daemon restarts into a new build with `exec` ([`super::ExecRestart`]),
//! which keeps its process ID. Every process the old image started (a supervisor, a verb
//! process, a `git` command still running at the restart) therefore stays a child of the
//! daemon, but the new image holds no `Child` for it, so nothing waits for it when it exits. A
//! child that nobody waits for stays in the process table as a zombie, and the daemon collected
//! hundreds a day until the user's process limit came into sight.
//!
//! So the daemon calls [`reap_inherited`] first thing at its start, before it starts any child
//! of its own: every child it has then came from an earlier image.

use std::thread;
use std::time::Duration;

use ignite_os::Native;
use ignite_os::occupants::Occupants;
use ignite_os::proc::{reap_child, reap_exited_children};

/// How often the children still running at the start are checked for having exited. They are
/// mostly supervisors of long commands, and a zombie costs only a process table entry, so the
/// check need not be frequent.
const POLL: Duration = Duration::from_secs(10);

/// Children of this process that no `Child` holds.
#[derive(Debug)]
pub(crate) struct Inherited {
    pids: Vec<u32>,
}

impl Inherited {
    /// The children an earlier image left running, after reaping the ones that have already
    /// exited, which the listing leaves out. Only correct before this image starts any child.
    fn take() -> (Inherited, usize) {
        let reaped = reap_exited_children();
        let pids = Native.children(std::process::id()).unwrap_or_else(|error| {
            eprintln!("ignite: cannot list the children a previous daemon started: {error}");
            Vec::new()
        });
        (Inherited { pids }, reaped)
    }

    /// Reaps the children that have exited, and forgets them.
    fn sweep(&mut self) {
        self.pids.retain(|&pid| !reap_child(pid));
    }

    fn is_empty(&self) -> bool {
        self.pids.is_empty()
    }
}

/// Reaps the children a previous daemon image left: now for the ones that have exited, and on a
/// thread for the rest as each exits. Must run before the daemon starts any child.
pub fn reap_inherited() {
    let (mut inherited, reaped) = Inherited::take();
    if reaped > 0 {
        eprintln!("ignite: reaped {reaped} exited children a previous daemon started");
    }
    if inherited.is_empty() {
        return;
    }
    eprintln!(
        "ignite: will reap {} running children a previous daemon started",
        inherited.pids.len()
    );
    let spawned = thread::Builder::new()
        .name("ignite-reap-inherited".to_owned())
        .spawn(move || {
            while !inherited.is_empty() {
                thread::sleep(POLL);
                inherited.sweep();
            }
        });
    if let Err(error) = spawned {
        eprintln!("ignite: cannot reap the children a previous daemon started: {error}");
    }
}

// These tests inspect Unix zombie processes, which remain until a parent waits.
#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;

    use ignite_os::Native;
    use ignite_os::occupants::Occupants;
    use ignite_os::proc::Processes;

    use super::Inherited;

    /// The process table's state letters for `pid`, empty once it is gone.
    fn state(pid: u32) -> String {
        let out = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// A supervisor started as the leader of its own group, as the daemon starts one, whose
    /// `Child` was lost as an `exec` into a new build loses it, is listed and then reaped.
    #[test]
    fn a_child_without_a_handle_is_listed_and_reaped_once_it_exits() {
        let group = Native
            .spawn_group(
                Command::new("sh")
                    .args(["-c", "read line"])
                    .stdin(std::process::Stdio::piped()),
            )
            .unwrap();
        let pid = group.child.id();
        let mut stdin = group.child.stdin;
        assert!(Native.children(std::process::id()).unwrap().contains(&pid));
        let mut inherited = Inherited { pids: vec![pid] };
        inherited.sweep();
        assert!(!inherited.is_empty(), "a running child was taken as reaped");

        drop(stdin.take());
        while !state(pid).starts_with('Z') {
            std::thread::yield_now();
        }
        inherited.sweep();
        assert!(inherited.is_empty());
        assert_eq!(state(pid), "", "the process is still in the process table");
    }

    /// A child that exited under an earlier image, whose `Child` that image lost, is reaped as
    /// the daemon starts. `take` reaps every exited child of the process, which is safe because
    /// nextest runs each test in a process of its own.
    #[test]
    fn a_child_that_exited_before_the_start_is_reaped_at_the_start() {
        let group = Native
            .spawn_group(Command::new("sh").args(["-c", "exit 0"]))
            .unwrap();
        let pid = group.child.id();
        drop(group);
        while !state(pid).starts_with('Z') {
            std::thread::yield_now();
        }
        let (inherited, reaped) = Inherited::take();
        assert!(reaped >= 1);
        assert!(!inherited.pids.contains(&pid));
        assert_eq!(state(pid), "", "the process is still in the process table");
    }
}
