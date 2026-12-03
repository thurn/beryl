//! The Linux half of `usage`.
//!
//! `waitid` with `WNOWAIT` waits for a child without reaping it and returns the child's
//! resource record: the CPU time of the child and of every descendant that was reaped up to it,
//! and the largest resident set any of them had (`ru_maxrss`). That is the leader's final use,
//! which [`UsageReader::reap`] returns. Linux has no counter of instructions retired that any
//! process may read, so `instructions` is `None`.
//!
//! While the command runs, [`TreeMeter`] reads `/proc/<pid>/stat` of every process in the
//! command's process group a few times a second and keeps the last reading of each one that goes
//! away, as the macOS half does. A process that left the group with `setsid` is not counted
//! unless its CPU time reaches the leader through the processes that reap it.

use std::collections::{HashMap, HashSet};
use std::io;
use std::mem::MaybeUninit;
use std::process::{Child, ExitStatus};

use super::{ProcessUsage, UsageReader};
use crate::Native;
use crate::procfs::{self, Stat};

impl UsageReader for Native {
    fn sample(&self, pid: u32) -> io::Result<ProcessUsage> {
        let group = procfs::stat(pid)?.group;
        // The descendants are the rest of the process group that `pid` leads, as
        // `Processes::spawn_group` starts commands. A process that leads no group is read alone,
        // so its group's other processes, which it did not start, are not counted.
        let members = if group == pid {
            procfs::group_members(group)?
        } else {
            vec![pid]
        };
        let mut total = ProcessUsage::default();
        for member in members {
            // A process that exits between the listing and the reading is skipped.
            if let Ok(stat) = procfs::stat(member) {
                total.cpu_s += cpu_seconds(&stat);
                total.peak_bytes += procfs::page_bytes(stat.resident_pages);
            }
        }
        Ok(total)
    }

    /// The CPU time includes the children `child` reaped, and theirs in turn, and the peak
    /// memory is the largest of the process and those descendants.
    fn reap(&self, child: &mut Child) -> io::Result<(ExitStatus, ProcessUsage)> {
        let pid = libc::id_t::try_from(child.id())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not a process ID"))?;
        let record = wait_without_reaping(pid)?;
        // Reap it even if the reading failed, so no zombie is left behind, and so that `child`
        // keeps its exit status for whoever waits for it again.
        let status = child.wait()?;
        Ok((
            status,
            ProcessUsage {
                cpu_s: seconds(record.ru_utime) + seconds(record.ru_stime),
                instructions: None,
                // Linux reports the largest resident set in KiB.
                peak_bytes: u64::try_from(record.ru_maxrss).unwrap_or(0) * 1024,
            },
        ))
    }
}

/// Blocks until `pid` has exited, leaving it unreaped, and returns its resource record: the
/// process's own use and that of the descendants it reaped.
///
/// The `waitid` of the C library has no record to fill, so this calls the system call, whose
/// fifth argument is one. Linux fills it even with `WNOWAIT`.
fn wait_without_reaping(pid: libc::id_t) -> io::Result<libc::rusage> {
    loop {
        let mut info = MaybeUninit::<libc::siginfo_t>::zeroed();
        let mut record = MaybeUninit::<libc::rusage>::zeroed();
        // SAFETY: `info` and `record` are writable records of the sizes the call writes.
        let result = unsafe {
            libc::syscall(
                libc::SYS_waitid,
                libc::P_PID,
                pid,
                info.as_mut_ptr(),
                libc::WEXITED | libc::WNOWAIT,
                record.as_mut_ptr(),
            )
        };
        if result == 0 {
            // SAFETY: the call succeeded, so it filled the record; it was zeroed before.
            return Ok(unsafe { record.assume_init() });
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// The resource use of a command's whole process group: the descendants it started as well
/// as the command itself.
///
/// Call [`TreeMeter::sample`] about once a second while the command runs and once more after
/// reaping the leader, then [`TreeMeter::finish`] with the leader's use from
/// [`UsageReader::reap`].
///
/// The CPU time is the leader's, which holds every descendant that was reaped by the leader or
/// by a descendant that was itself reaped, plus the descendants whose time cannot have reached
/// the leader: those still in the group at the last sample, and those that had lost their
/// parent when last read, so that process 1 (or a subreaper) will reap them. A descendant that
/// loses its parent and exits between two samples is not counted.
#[derive(Debug, Default)]
pub struct TreeMeter {
    group: u64,
    leader: u32,
    /// The last reading of each descendant, keyed by its PID and start time so that a reused
    /// PID counts as a new process.
    last: HashMap<(u32, u64), Descendant>,
    /// The descendants in the group at the latest sample.
    present: HashSet<(u32, u64)>,
    /// The most memory the whole group held at one sample.
    peak_bytes: u64,
}

/// A descendant's last reading.
#[derive(Clone, Copy, Debug)]
struct Descendant {
    /// The CPU seconds it and the children it reaped used.
    tree_cpu_s: f64,
    /// Its parent had exited, so process 1 will reap it instead of a process in the tree.
    orphaned: bool,
}

/// The PID that adopts a process whose parent exits, unless a subreaper is nearer.
const INIT: u32 = 1;

impl TreeMeter {
    /// Meters the process group `group`, whose leader `leader` is read exactly when reaped.
    pub fn new(group: u64, leader: u32) -> Self {
        TreeMeter {
            group,
            leader,
            ..TreeMeter::default()
        }
    }

    /// Reads every process now in the group.
    pub fn sample(&mut self) -> io::Result<()> {
        // If the group cannot be listed, no descendant is known to be present, so `finish`
        // cannot count one that the leader has already counted.
        self.present.clear();
        let group = u32::try_from(self.group)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not a process group"))?;
        let mut held = 0;
        for pid in procfs::group_members(group)? {
            let Ok(stat) = procfs::stat(pid) else {
                continue;
            };
            held += procfs::page_bytes(stat.resident_pages);
            if pid != self.leader {
                let key = (pid, stat.start);
                self.last.insert(
                    key,
                    Descendant {
                        tree_cpu_s: cpu_seconds(&stat),
                        orphaned: stat.parent == INIT,
                    },
                );
                self.present.insert(key);
            }
        }
        self.peak_bytes = self.peak_bytes.max(held);
        Ok(())
    }

    /// The group's total. `leader` is the leader's use from [`UsageReader::reap`], whose CPU
    /// time includes the descendants that were reaped back up to it.
    pub fn finish(&self, leader: ProcessUsage) -> ProcessUsage {
        let mut total = leader;
        for (key, descendant) in &self.last {
            // A descendant still present was not reaped by the leader's tree, and one that lost
            // its parent never will be: their time is not in the leader's record.
            if self.present.contains(key) || descendant.orphaned {
                total.cpu_s += descendant.tree_cpu_s;
            }
        }
        total.peak_bytes = self.peak_bytes.max(leader.peak_bytes);
        total
    }
}

impl Native {
    /// See `HostCpu::tree_cpu_seconds`: every member of process group `group` and, through
    /// their child lists, every process they started that left the group, each counted once
    /// with the time of the children it reaped. A process that exits during the scan is skipped.
    pub(crate) fn tree_cpu_seconds_of(group: u64) -> io::Result<f64> {
        let group = u32::try_from(group)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not a process group"))?;
        let processes = Processes::read()?;
        let members = processes
            .stats
            .iter()
            .filter(|(_, stat)| stat.group == group)
            .map(|(&pid, _)| pid)
            .collect();
        Ok(processes.cpu_seconds(members, &mut HashSet::new()))
    }

    /// See `HostCpu::process_tree_cpu_seconds`: `pid` and every process it started, through any
    /// number of generations, whatever their process groups. A process that is gone reads as 0.
    pub(crate) fn process_tree_cpu_seconds_of(pid: u32) -> io::Result<f64> {
        Ok(Processes::read()?.cpu_seconds(vec![pid], &mut HashSet::new()))
    }

    /// See `HostCpu::process_trees_cpu_seconds`: each root's tree, with a process that an
    /// earlier root's tree holds counted under that root only. A root that has exited is left
    /// out.
    pub(crate) fn process_trees_cpu_seconds_of(roots: &[u32]) -> io::Result<Vec<(u32, f64)>> {
        let processes = Processes::read()?;
        let mut seen = HashSet::new();
        let mut readings = Vec::with_capacity(roots.len());
        for &root in roots {
            if seen.contains(&root) || processes.stats.contains_key(&root) {
                readings.push((root, processes.cpu_seconds(vec![root], &mut seen)));
            }
        }
        Ok(readings)
    }
}

/// Every process at one moment, read once so that walking a tree does not scan `/proc` for each
/// process in it.
struct Processes {
    stats: HashMap<u32, Stat>,
    children: HashMap<u32, Vec<u32>>,
}

impl Processes {
    fn read() -> io::Result<Self> {
        let mut stats = HashMap::new();
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for pid in procfs::all_pids()? {
            // A process that exits during the scan is skipped.
            if let Ok(stat) = procfs::stat(pid) {
                children.entry(stat.parent).or_default().push(pid);
                stats.insert(pid, stat);
            }
        }
        Ok(Processes { stats, children })
    }

    /// The CPU seconds of every process in `roots` and, through their child lists, every process
    /// they started, each counted once with the time of the children it reaped. A process in
    /// `seen` is skipped, and `seen` gains every process counted.
    fn cpu_seconds(&self, roots: Vec<u32>, seen: &mut HashSet<u32>) -> f64 {
        let mut pending = roots;
        let mut total = 0.0;
        while let Some(pid) = pending.pop() {
            if !seen.insert(pid) {
                continue;
            }
            let Some(stat) = self.stats.get(&pid) else {
                continue;
            };
            total += cpu_seconds(stat);
            pending.extend(self.children.get(&pid).into_iter().flatten());
        }
        total
    }
}

/// The CPU seconds a process used, with those of the children it reaped.
fn cpu_seconds(stat: &Stat) -> f64 {
    procfs::seconds(stat.own_ticks + stat.children_ticks)
}

fn seconds(time: libc::timeval) -> f64 {
    time.tv_sec as f64 + f64::from(time.tv_usec as i32) / 1e6
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hostcpu::HostCpu;
    use std::process::Command;
    use std::time::{Duration, Instant};

    /// A shell that runs a counting loop in a child shell of its own, which the first shell
    /// reaps.
    fn count_in_a_child() -> Command {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "sh -c 'i=0; while [ $i -lt 200000 ]; do i=$((i+1)); done'; true",
        ]);
        command
    }

    #[test]
    fn reaping_returns_the_exit_code_and_the_cpu_time_of_a_reaped_descendant() {
        let mut child = count_in_a_child().spawn().unwrap();
        let (status, usage) = Native.reap(&mut child).unwrap();
        assert!(status.success());
        assert!(usage.cpu_s > 0.0, "{usage:?}");
        assert!(usage.peak_bytes > 0);
        assert_eq!(usage.instructions, None);

        let mut failing = Command::new("sh").args(["-c", "exit 3"]).spawn().unwrap();
        assert_eq!(Native.reap(&mut failing).unwrap().0.code(), Some(3));
    }

    #[test]
    fn a_signaled_child_reports_its_signal() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        // SAFETY: `kill` only reads its integer arguments.
        unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGKILL) };
        let (status, _) = Native.reap(&mut child).unwrap();
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&status),
            Some(libc::SIGKILL)
        );
    }

    #[test]
    fn sampling_counts_a_running_process_and_a_gone_one_is_an_error() {
        // The test's own process: a child sampled just after its spawn may not have exec'd yet
        // and can have no resident pages.
        let usage = Native.sample(std::process::id()).unwrap();
        assert!(usage.peak_bytes > 0);
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(Native.sample(child.id()).is_err());
    }

    /// A leader that exits while a busy descendant keeps running in its group: the leader's own
    /// record cannot hold the descendant's time, so the meter adds it.
    #[test]
    fn the_tree_meter_counts_a_descendant_that_outlives_the_leader() {
        let mut command = Command::new("sh");
        command.args(["-c", "sh -c 'while :; do :; done' & exit 0"]);
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut leader = command.spawn().unwrap();
        let id = leader.id();
        let mut meter = TreeMeter::new(u64::from(id), id);
        let (_, leader_usage) = Native.reap(&mut leader).unwrap();
        let start = Instant::now();
        while meter.present.is_empty() && start.elapsed() < Duration::from_secs(5) {
            meter.sample().unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(300));
        meter.sample().unwrap();
        // SAFETY: `kill` only reads its integer arguments.
        unsafe { libc::kill(-(id as libc::pid_t), libc::SIGKILL) };
        assert!(!meter.present.is_empty(), "the descendant was not seen");
        let total = meter.finish(leader_usage);
        assert!(
            total.cpu_s > leader_usage.cpu_s,
            "{total:?} {leader_usage:?}"
        );
        assert!(total.peak_bytes > 0);
    }

    #[test]
    fn process_trees_count_each_process_once_and_leave_out_the_dead() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let me = std::process::id();
        let roots = [child.id(), me, child.id()];
        let readings = Native.process_trees_cpu_seconds(&roots).unwrap();
        assert_eq!(readings.len(), 3);
        // The second reading of `child` found it already counted.
        assert_eq!(readings[2], (child.id(), 0.0));
        child.kill().unwrap();
        child.wait().unwrap();
        // A root that no longer runs is left out.
        let gone = Native.process_trees_cpu_seconds(&[child.id(), me]).unwrap();
        assert_eq!(gone.iter().map(|(pid, _)| *pid).collect::<Vec<_>>(), [me]);
        assert!(Native.process_tree_cpu_seconds(me).unwrap() >= 0.0);
        assert!(Native.tree_cpu_seconds(u64::from(me)).is_ok());
    }
}
