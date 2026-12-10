//! Which processes inside a tree stop a cleanup of its build outputs.
//!
//! A cleanup deletes compiled output from under every command that uses it, so it waits for
//! processes inside the tree to exit. A process that is only waiting on Ignite must not count,
//! or the cleanup waits for a process that waits for the cleanup. In November 2026 a landing
//! waited ten minutes before cleaning a tree because the agent that started it ran
//! `cd <tree> && ignite wait <handle> | tail` from a shell: the `ignite` client, the shell
//! and `tail` all had their working directory in the tree, and only the client's ancestors
//! were spared. The cleanup went ahead only when the agent's shell timed out and was killed.
//!
//! Commands Ignite supervises hold the tree's command lock and are waited for through it, so
//! the occupants that matter here are commands an agent started by hand, such as `cargo` or a
//! development server.

use std::collections::BTreeSet;
use std::path::Path;

use ignite_os::Native;
use ignite_os::occupants::{Occupant, Occupants as _};

/// What [`blocking`] needs to know about the machine's processes.
pub(super) struct Machine<'a> {
    /// The parent of a process.
    pub parent: &'a dyn Fn(u32) -> Option<u32>,
    /// The process group of a process.
    pub group: &'a dyn Fn(u32) -> Option<u32>,
    /// Whether the process is an `ignite` client, which only talks to the daemon.
    pub client: &'a dyn Fn(&Occupant) -> bool,
    /// The daemon's own process group, which is never spared as a whole: it holds everything
    /// the daemon started.
    pub own_group: Option<u32>,
}

/// The occupants of `tree` that a cleanup waits for.
///
/// `spared` are the processes already known to wait on Ignite: the daemon, and the callers
/// of the commands running in the tree with their ancestors. Also spared are every `ignite`
/// client inside the tree with its ancestors, such as a second shell's `ignite wait`, and the
/// other processes in the process group of any of those, such as `tail` in
/// `ignite land | tail`, since a shell puts one command line in one group. A process in a
/// spared group still counts when its executable is inside the tree, such as a test binary,
/// because the cleanup would delete that executable.
pub(super) fn blocking(
    tree: &Path,
    occupants: Vec<Occupant>,
    mut spared: BTreeSet<u32>,
    machine: &Machine<'_>,
) -> Vec<Occupant> {
    for client in occupants.iter().filter(|o| (machine.client)(o)) {
        let mut at = Some(client.pid);
        while let Some(pid) = at.filter(|&pid| pid > 1 && spared.insert(pid)) {
            at = (machine.parent)(pid);
        }
    }
    let groups: BTreeSet<u32> = spared
        .iter()
        .filter_map(|&pid| (machine.group)(pid))
        .filter(|&group| group > 1 && Some(group) != machine.own_group)
        .collect();
    occupants
        .into_iter()
        .filter(|o| !spared.contains(&o.pid))
        .filter(|o| {
            let runs_from_tree = o.executable.as_deref().is_some_and(|e| e.starts_with(tree));
            runs_from_tree || (machine.group)(o.pid).is_none_or(|g| !groups.contains(&g))
        })
        .collect()
}

/// The daemon and `caller`, if any, with all their ancestors: processes a cleanup spares.
pub(crate) fn caller_processes(caller: Option<u32>) -> BTreeSet<u32> {
    let mut spared = BTreeSet::new();
    for start in [Some(std::process::id()), caller].into_iter().flatten() {
        let mut at = Some(start);
        while let Some(pid) = at.filter(|&pid| pid > 1 && spared.insert(pid)) {
            at = Native.parent(pid);
        }
    }
    spared
}

/// A process by its executable's name and PID, or by its PID alone.
pub(super) fn describe_occupant(process: &Occupant) -> String {
    process
        .executable
        .as_deref()
        .and_then(Path::file_name)
        .map_or_else(
            || format!("PID {}", process.pid),
            |exe| format!("{} (PID {})", exe.to_string_lossy(), process.pid),
        )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use super::*;

    const TREE: &str = "/trees/tree-04";

    fn occupant(pid: u32, exe: &str) -> Occupant {
        Occupant {
            pid,
            executable: Some(PathBuf::from(exe)),
            cwd: Some(PathBuf::from(TREE)),
        }
    }

    /// Processes as `(pid, parent, group)`.
    fn run(occupants: &[Occupant], table: &[(u32, u32, u32)], spared: &[u32]) -> Vec<u32> {
        let parents: BTreeMap<u32, u32> = table.iter().map(|&(p, parent, _)| (p, parent)).collect();
        let groups: BTreeMap<u32, u32> = table.iter().map(|&(p, _, g)| (p, g)).collect();
        let machine = Machine {
            parent: &|pid| parents.get(&pid).copied(),
            group: &|pid| groups.get(&pid).copied(),
            client: &|o| {
                o.executable
                    .as_deref()
                    .is_some_and(|e| e.ends_with("ignite"))
            },
            own_group: Some(1000),
        };
        let spared = spared.iter().copied().collect();
        blocking(Path::new(TREE), occupants.to_vec(), spared, &machine)
            .into_iter()
            .map(|o| o.pid)
            .collect()
    }

    #[test]
    fn a_shell_waiting_on_ignite_from_inside_the_tree_does_not_block_the_cleanup() {
        // `cd tree && ignite wait L-1 | tail` in shell 10: zsh 10, ignite 11, tail 12.
        let occupants = [
            occupant(10, "/bin/zsh"),
            occupant(11, "/usr/local/bin/ignite"),
            occupant(12, "/usr/bin/tail"),
        ];
        let table = [(10, 5, 10), (11, 10, 10), (12, 10, 10)];
        assert_eq!(run(&occupants, &table, &[]), Vec::<u32>::new());
    }

    #[test]
    fn the_other_side_of_the_callers_pipe_does_not_block_the_cleanup() {
        // `ignite land | tail`: the landing's caller is 21, `tail` 22 is its sibling.
        let occupants = [occupant(22, "/usr/bin/tail")];
        let table = [(20, 5, 20), (21, 20, 20), (22, 20, 20)];
        assert_eq!(run(&occupants, &table, &[21, 20]), Vec::<u32>::new());
    }

    #[test]
    fn a_hand_run_build_or_a_binary_from_the_tree_still_blocks_the_cleanup() {
        // `cargo` 31 runs in another shell; test binary 13 runs from the tree in the waiting
        // shell's own group, and process 41 shares the daemon's group.
        let occupants = [
            occupant(11, "/usr/local/bin/ignite"),
            occupant(13, &format!("{TREE}/target/debug/deps/all-1234")),
            occupant(31, "/Users/me/.cargo/bin/cargo"),
            occupant(41, "/usr/bin/python3"),
        ];
        let table = [
            (11, 10, 10),
            (13, 10, 10),
            (31, 30, 30),
            (41, 1000, 1000),
            (999, 1, 1000),
        ];
        assert_eq!(run(&occupants, &table, &[999]), vec![13, 31, 41]);
    }
}
