//! Linux's `/proc`, which `hostcpu`, `usage` and `occupants` read: the list of processes and the
//! fields of `/proc/<pid>/stat` that say who a process's parent and group are and how much CPU
//! time and memory it has used. See `proc(5)`.

use std::fs;
use std::io;

/// The fields of `/proc/<pid>/stat` that Ignite uses. Times are in clock ticks, converted by
/// [`seconds`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stat {
    /// `R`, `S`, `D`, `Z` (waiting to be reaped), `T`, `X` and so on.
    pub state: u8,
    pub parent: u32,
    pub group: u32,
    /// CPU ticks the process itself spent in user and in kernel mode.
    pub own_ticks: u64,
    /// CPU ticks of the children it has reaped, each with the children it reaped in turn.
    pub children_ticks: u64,
    /// When the process started, in ticks after boot. With the process ID it names one process,
    /// since IDs are reused.
    pub start: u64,
    /// Resident memory in pages.
    pub resident_pages: u64,
}

impl Stat {
    /// Whether the process has exited but waits for its parent to reap it.
    pub fn is_zombie(&self) -> bool {
        matches!(self.state, b'Z' | b'X')
    }
}

/// Every process ID that has a directory in `/proc`.
pub(crate) fn all_pids() -> io::Result<Vec<u32>> {
    let mut pids = Vec::new();
    for entry in fs::read_dir("/proc")? {
        if let Some(pid) = entry?.file_name().to_str().and_then(|n| n.parse().ok()) {
            pids.push(pid);
        }
    }
    Ok(pids)
}

/// The stat of `pid`, or an error once it has exited.
pub(crate) fn stat(pid: u32) -> io::Result<Stat> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    parse_stat(&text)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "cannot read /proc/<pid>/stat"))
}

/// Reads `/proc/<pid>/stat`: `pid (comm) state ppid pgrp session tty_nr tpgid flags minflt
/// cminflt majflt cmajflt utime stime cutime cstime priority nice threads itrealvalue starttime
/// vsize rss ...`. The command name is in parentheses and may itself hold spaces and
/// parentheses, so the fields are counted from the last `)`.
pub(crate) fn parse_stat(text: &str) -> Option<Stat> {
    let (_, rest) = text.rsplit_once(')')?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let number = |index: usize| fields.get(index)?.parse::<u64>().ok();
    Some(Stat {
        state: *fields.first()?.as_bytes().first()?,
        parent: u32::try_from(number(1)?).ok()?,
        group: u32::try_from(number(2)?).ok()?,
        own_ticks: number(11)? + number(12)?,
        children_ticks: number(13)? + number(14)?,
        start: number(19)?,
        resident_pages: number(21)?,
    })
}

/// The value of `name` in `/proc/meminfo`, in KiB.
pub(crate) fn meminfo_kib(meminfo: &str, name: &str) -> Option<u64> {
    let rest = meminfo.lines().find_map(|line| {
        let (key, rest) = line.split_once(':')?;
        (key == name).then_some(rest)
    })?;
    rest.split_whitespace().next()?.parse().ok()
}

/// Seconds in `ticks` of the kernel's clock (`sysconf(_SC_CLK_TCK)`, 100 on every Linux Ignite
/// runs on).
pub(crate) fn seconds(ticks: u64) -> f64 {
    // SAFETY: `sysconf` only reads its argument.
    let per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    ticks as f64 / per_second.max(1) as f64
}

/// Bytes in `pages` of resident memory.
pub(crate) fn page_bytes(pages: u64) -> u64 {
    // SAFETY: `sysconf` only reads its argument.
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    pages * size.max(1) as u64
}

/// The PIDs of every live process in process group `group`, a zombie leader included.
pub(crate) fn group_members(group: u32) -> io::Result<Vec<u32>> {
    let mut members = Vec::new();
    for pid in all_pids()? {
        // A process that exits during the scan is skipped.
        if stat(pid).is_ok_and(|stat| stat.group == group) {
            members.push(pid);
        }
    }
    members.sort_unstable();
    Ok(members)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_fields_from_the_last_parenthesis_of_an_awkward_command_name() {
        let text = "4242 (a) b (c) S 7 42 42 0 -1 4194304 10 20 30 40 111 222 333 444 20 0 3 0 5555 \
                    123456 789 18446744073709551615";
        let stat = parse_stat(text).unwrap();
        assert_eq!(stat.state, b'S');
        assert_eq!((stat.parent, stat.group), (7, 42));
        assert_eq!(
            (stat.own_ticks, stat.children_ticks),
            (111 + 222, 333 + 444)
        );
        assert_eq!((stat.start, stat.resident_pages), (5555, 789));
        assert!(!stat.is_zombie());
        assert_eq!(parse_stat("4242 (x"), None);
    }

    #[test]
    fn reads_this_process() {
        let me = std::process::id();
        let stat = stat(me).unwrap();
        assert!(stat.resident_pages > 0);
        assert!(all_pids().unwrap().contains(&me));
        assert!(group_members(stat.group).unwrap().contains(&me));
    }

    #[test]
    fn reads_a_value_of_meminfo_in_kib() {
        let meminfo = "MemTotal:       16000 kB\nMemAvailable:    8192 kB\nSwapTotal: 0 kB\n";
        assert_eq!(meminfo_kib(meminfo, "MemAvailable"), Some(8192));
        assert_eq!(meminfo_kib(meminfo, "Mem"), None);
        assert_eq!(meminfo_kib(meminfo, "SwapFree"), None);
    }
}
