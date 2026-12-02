//! The Linux half of `occupants`: every process is listed from `/proc`, and each one's working
//! directory and executable are the targets of its `/proc/<pid>/cwd` and `/proc/<pid>/exe`
//! links. The parent and group are in `/proc/<pid>/stat`.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::unix::end;
use super::{Occupant, Occupants};
use crate::Native;
use crate::procfs;

impl Occupants for Native {
    fn occupants(&self, dir: &Path) -> io::Result<Vec<Occupant>> {
        let dir = crate::paths::canonicalize(dir)?;
        let mut found = Vec::new();
        for pid in procfs::all_pids()? {
            if pid == 0 || zombie_or_gone(pid) {
                continue;
            }
            // A process this user may not inspect has no readable links, and is left out.
            let cwd = link(pid, "cwd");
            let executable = link(pid, "exe");
            let inside =
                |path: &Option<PathBuf>| path.as_ref().is_some_and(|p| p.starts_with(&dir));
            if inside(&cwd) || inside(&executable) {
                found.push(Occupant {
                    pid,
                    executable,
                    cwd,
                });
            }
        }
        Ok(found)
    }

    fn parent(&self, pid: u32) -> Option<u32> {
        procfs::stat(pid).ok().map(|stat| stat.parent)
    }

    fn children(&self, pid: u32) -> io::Result<Vec<u32>> {
        let mut children = Vec::new();
        for child in procfs::all_pids()? {
            if procfs::stat(child).is_ok_and(|stat| stat.parent == pid && !stat.is_zombie()) {
                children.push(child);
            }
        }
        Ok(children)
    }

    fn group(&self, pid: u32) -> Option<u32> {
        procfs::stat(pid).ok().map(|stat| stat.group)
    }

    fn end(&self, pids: &[u32], grace: Duration) -> io::Result<Vec<u32>> {
        end(pids, grace, zombie_or_gone)
    }
}

/// Whether the process has exited, counting one that waits for its parent to reap it.
fn zombie_or_gone(pid: u32) -> bool {
    !procfs::stat(pid).is_ok_and(|stat| !stat.is_zombie())
}

/// Where `/proc/<pid>/<name>` points. The kernel appends ` (deleted)` to the target of a link
/// whose file was removed, such as an executable replaced by an update, and the path without it
/// is what the process was started from.
fn link(pid: u32, name: &str) -> Option<PathBuf> {
    let target = std::fs::read_link(format!("/proc/{pid}/{name}")).ok()?;
    match target
        .to_str()
        .and_then(|text| text.strip_suffix(" (deleted)"))
    {
        Some(path) => Some(PathBuf::from(path)),
        None => Some(target),
    }
}
