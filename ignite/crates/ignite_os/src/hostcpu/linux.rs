//! The Linux half of `hostcpu`: the kernel's CPU tick counters in `/proc/stat`, the memory
//! figures in `/proc/meminfo` and the per-process times in `/proc/<pid>/stat`.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::sync::Mutex;
use std::thread;

use super::{HostCpu, NATIVE_WINDOW, no_reading};
use crate::Native;
use crate::procfs::meminfo_kib;

/// How many times `Native::busy` doubles its window when no tick passed.
const WINDOW_DOUBLINGS: u32 = 3;

/// A CPU reader that remembers its own previous reading: the tick counters at the previous
/// call to `busy`. Each meter has its own, so two meters never take each other's baseline.
#[derive(Debug, Default)]
pub struct HostMeter {
    previous: Mutex<Option<Ticks>>,
}

impl HostMeter {
    pub fn new() -> Self {
        Self::default()
    }
}

/// The ticks that all cores together have spent working and idle since boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ticks {
    busy: u64,
    idle: u64,
}

impl HostCpu for HostMeter {
    fn cores(&self) -> u32 {
        Native.cores()
    }

    fn physical_cores(&self) -> u32 {
        Native.physical_cores()
    }

    fn busy(&self) -> io::Result<f64> {
        let now = cpu_ticks()?;
        let mut previous = self
            .previous
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(before) = *previous else {
            *previous = Some(now);
            return Err(no_reading());
        };
        // When no tick passed, the older reading stays the baseline, so the next call measures
        // over the longer interval instead of reporting zero.
        let busy = busy_fraction(before, now).ok_or_else(no_reading)?;
        *previous = Some(now);
        Ok(busy)
    }

    fn free_memory_mb(&self) -> io::Result<u64> {
        Native.free_memory_mb()
    }

    fn swap_used_mb(&self) -> io::Result<u64> {
        Native.swap_used_mb()
    }

    fn tree_cpu_seconds(&self, group: u64) -> io::Result<f64> {
        Native.tree_cpu_seconds(group)
    }

    fn process_tree_cpu_seconds(&self, pid: u32) -> io::Result<f64> {
        Native.process_tree_cpu_seconds(pid)
    }

    fn process_trees_cpu_seconds(&self, roots: &[u32]) -> io::Result<Vec<(u32, f64)>> {
        Native.process_trees_cpu_seconds(roots)
    }
}

impl HostCpu for Native {
    /// The logical cores this process may run on, which is the container's share when a
    /// container limits it.
    fn cores(&self) -> u32 {
        thread::available_parallelism().map_or(1, |cores| cores.get() as u32)
    }

    /// The number of distinct sets of hardware threads that share a core, from each logical
    /// CPU's `thread_siblings_list`, which exists on every architecture.
    fn physical_cores(&self) -> u32 {
        let mut cores = HashSet::new();
        for logical in 0..self.cores().max(1) * 4 {
            let path =
                format!("/sys/devices/system/cpu/cpu{logical}/topology/thread_siblings_list");
            if let Ok(siblings) = fs::read_to_string(path) {
                cores.insert(siblings.trim().to_owned());
            }
        }
        u32::try_from(cores.len())
            .ok()
            .filter(|&count| count > 0)
            .map_or_else(|| self.cores(), |count| count.min(self.cores()))
    }

    /// Reads the counters twice, [`NATIVE_WINDOW`] apart, because `Native` keeps no state. When
    /// no tick passed, the window is doubled and tried again, up to [`WINDOW_DOUBLINGS`] times,
    /// measuring from the first reading. A caller that reads repeatedly uses a [`HostMeter`].
    fn busy(&self) -> io::Result<f64> {
        let before = cpu_ticks()?;
        let mut window = NATIVE_WINDOW;
        for _ in 0..=WINDOW_DOUBLINGS {
            thread::sleep(window);
            if let Some(busy) = busy_fraction(before, cpu_ticks()?) {
                return Ok(busy);
            }
            window *= 2;
        }
        Err(no_reading())
    }

    /// `MemAvailable`: the kernel's estimate of what it can hand out without swapping,
    /// counting reclaimable cache.
    fn free_memory_mb(&self) -> io::Result<u64> {
        let meminfo = fs::read_to_string("/proc/meminfo")?;
        meminfo_kib(&meminfo, "MemAvailable")
            .map(|kib| kib / 1024)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }

    fn swap_used_mb(&self) -> io::Result<u64> {
        let meminfo = fs::read_to_string("/proc/meminfo")?;
        let total = meminfo_kib(&meminfo, "SwapTotal");
        let free = meminfo_kib(&meminfo, "SwapFree");
        total
            .zip(free)
            .map(|(total, free)| total.saturating_sub(free) / 1024)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }

    fn tree_cpu_seconds(&self, group: u64) -> io::Result<f64> {
        Self::tree_cpu_seconds_of(group)
    }

    fn process_tree_cpu_seconds(&self, pid: u32) -> io::Result<f64> {
        Self::process_tree_cpu_seconds_of(pid)
    }

    fn process_trees_cpu_seconds(&self, roots: &[u32]) -> io::Result<Vec<(u32, f64)>> {
        Self::process_trees_cpu_seconds_of(roots)
    }
}

fn cpu_ticks() -> io::Result<Ticks> {
    let stat = fs::read_to_string("/proc/stat")?;
    parse_cpu_ticks(&stat)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "cannot read /proc/stat"))
}

/// The first line of `/proc/stat`, `cpu user nice system idle iowait irq softirq steal ...`,
/// totals every core. Time waiting for input and output counts as idle, as `top` counts it, and
/// time stolen by the hypervisor as busy, since the machine's cores were not available.
fn parse_cpu_ticks(stat: &str) -> Option<Ticks> {
    let line = stat.lines().next()?;
    let mut fields = line.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let ticks: Vec<u64> = fields.map_while(|field| field.parse().ok()).collect();
    let tick = |index: usize| ticks.get(index).copied().unwrap_or(0);
    if ticks.len() < 4 {
        return None;
    }
    Some(Ticks {
        busy: tick(0) + tick(1) + tick(2) + tick(5) + tick(6) + tick(7),
        idle: tick(3) + tick(4),
    })
}

/// The fraction of ticks between two readings that were not idle, or `None` if no tick passed.
fn busy_fraction(before: Ticks, now: Ticks) -> Option<f64> {
    let busy = now.busy.wrapping_sub(before.busy);
    let total = busy + now.idle.wrapping_sub(before.idle);
    (total != 0).then(|| busy as f64 / total as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reading is a fraction, or none: two readings a moment apart may see no tick, which is
    /// the case `busy` reports as an error instead of 0.
    fn assert_fraction_or_none(reading: io::Result<f64>) {
        match reading {
            Ok(busy) => assert!((0.0..=1.0).contains(&busy), "{busy}"),
            Err(error) => assert_eq!(error.kind(), io::ErrorKind::WouldBlock),
        }
    }

    #[test]
    fn busy_is_a_fraction() {
        assert_fraction_or_none(Native.busy());
    }

    #[test]
    fn a_meter_has_no_reading_on_its_first_call_and_each_meter_has_its_own_baseline() {
        let first = HostMeter::new();
        assert_eq!(first.busy().unwrap_err().kind(), io::ErrorKind::WouldBlock);
        // Another meter's first call does not take the first one's baseline.
        let second = HostMeter::new();
        assert_eq!(second.busy().unwrap_err().kind(), io::ErrorKind::WouldBlock);
        for meter in [&first, &second] {
            assert_fraction_or_none(meter.busy());
        }
    }

    #[test]
    fn reads_the_total_line_of_proc_stat_and_counts_everything_but_idle_as_busy() {
        let stat = "cpu  100 10 50 800 40 5 5 20 0 0\ncpu0 50 5 25 400 20 2 3 10 0 0\nintr 1\n";
        assert_eq!(
            parse_cpu_ticks(stat),
            Some(Ticks {
                busy: 100 + 10 + 50 + 5 + 5 + 20,
                idle: 840
            })
        );
        // Old kernels report only four counters.
        assert_eq!(
            parse_cpu_ticks("cpu 1 2 3 4\n"),
            Some(Ticks { busy: 6, idle: 4 })
        );
        assert_eq!(parse_cpu_ticks("cpu0 1 2 3 4\n"), None);
        assert_eq!(parse_cpu_ticks(""), None);
    }

    #[test]
    fn busy_fraction_is_the_busy_share_of_elapsed_ticks() {
        let before = Ticks { busy: 0, idle: 0 };
        let now = Ticks { busy: 50, idle: 50 };
        assert!((busy_fraction(before, now).unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(busy_fraction(now, now), None);
    }

    #[test]
    fn the_machine_has_cores_and_free_memory() {
        assert!(Native.cores() >= 1);
        assert!((1..=Native.cores()).contains(&Native.physical_cores()));
        assert!(Native.free_memory_mb().unwrap() > 0);
        // Swap may be zero, but it can be read.
        Native.swap_used_mb().unwrap();
    }
}
