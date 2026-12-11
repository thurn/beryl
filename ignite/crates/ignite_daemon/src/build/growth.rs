//! How many bytes a build is expected to add to the tree volume, and the bytes that admitted
//! builds still hold in reserve.
//!
//! A build is admitted when the volume's free space, less what the other admitted builds are
//! still expected to write, covers its own estimate (see `room`). The estimate is the largest
//! growth among the product's recent builds on this machine, plus a quarter for safety and never
//! under [`FLOOR`]. A product with fewer than [`MIN_SAMPLES`] measurements, as after an upgrade
//! from a release that measured nothing, uses the caller's fallback: half the tree ceiling, or
//! a quarter for a build whose outputs are already present (`room`).
//!
//! Growth is the free space when the build was admitted less the lowest free space read while
//! it ran (every [`RECHECK`] and once at its end), so transient scratch space counts. A build
//! that ran while another build was running or started is not measured, because the other
//! build's writes would be counted as its own. A build that started with none of its product's
//! output directories filled (a cold build) is estimated only from other cold builds, since an
//! incremental build adds far less.

use std::path::PathBuf;
use std::sync::{Condvar, Mutex, PoisonError};

use ignite_core::capacity::BYTES_PER_GB;
use ignite_core::ids::InputHash;

use super::room::RECHECK;
use super::{BuildManager, Request, State, lock};

/// A running build's request and input hash, the key of its flight.
pub(super) type FlightKey = (Request, InputHash);

/// How many recent measurements of a product the estimate looks at.
const RECENT: usize = 5;
/// How many measurements a product needs before its estimate replaces the fallback.
const MIN_SAMPLES: usize = 2;
/// The smallest estimate from measurements, so that a run of builds that added nothing does
/// not admit a build onto a nearly full volume.
pub(super) const FLOOR: u64 = 2 * BYTES_PER_GB;
/// A build whose outputs are already in its tree, such as one over a cloud checkout's unpacked
/// build pack, rebuilds only what changed. Without measurements it reserves the cold fallback
/// (half the tree ceiling) divided by this, so a quarter of the ceiling. Cloud containers start
/// with no measurements and their gates build several products at once, so no build there is
/// ever measured. With the cold fallback, two warm builds reserved 40 GB on containers with 30
/// to 37 GB free, while the lowest free space any cloud gate actually reached was 8 GB. Warm
/// builds measured on a fleet machine added 0 to 13 GB, most under 5 GB.
pub(super) const WARM_FALLBACK_SHARE: u64 = 2;

/// One measured build of a product.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sample {
    pub(super) bytes: u64,
    pub(super) cold: bool,
}

/// The bytes a build is expected to add.
#[derive(Clone, Copy, Debug)]
pub(super) struct Estimate {
    /// What the build reserves: the measured high-water mark with its margin, or the fallback.
    pub(super) bytes: u64,
    /// The largest recent growth itself, when enough measurements exist.
    pub(super) measured: Option<u64>,
}

/// The estimate for a build of a product with `samples` (oldest first).
pub(super) fn estimate(samples: &[Sample], cold: bool, fallback: u64) -> Estimate {
    let recent: Vec<u64> = samples
        .iter()
        .rev()
        .filter(|sample| sample.cold || !cold)
        .take(RECENT)
        .map(|sample| sample.bytes)
        .collect();
    match recent.iter().max() {
        Some(&high) if recent.len() >= MIN_SAMPLES => Estimate {
            bytes: high.saturating_add(high / 4).max(FLOOR),
            measured: Some(high),
        },
        _ => Estimate {
            bytes: fallback,
            measured: None,
        },
    }
}

/// An admitted build's claim on the tree volume, removed when its flight ends however it ends.
#[derive(Debug)]
pub(super) struct Reservation {
    pub(super) bytes: u64,
    root: PathBuf,
    /// The free space when the build was admitted; `None` when it could not be read.
    start_free: Option<u64>,
    /// The lowest free space read since.
    low_free: Option<u64>,
    /// [`State::started`] when the build was admitted.
    started: u64,
    /// Whether another build was running at admission or admitted since.
    shared: bool,
    cold: bool,
}

impl Reservation {
    /// The bytes the build is still expected to write while the volume has `free`.
    fn remaining(&self, free: u64) -> u64 {
        let written = self
            .start_free
            .map_or(0, |start| start.saturating_sub(free));
        self.bytes.saturating_sub(written)
    }

    /// The growth to remember once the build has succeeded: `None` when it was not measured
    /// or shared the volume with another build.
    fn growth(&self, started_now: u64) -> Option<Sample> {
        let (Some(start), Some(low)) = (self.start_free, self.low_free) else {
            return None;
        };
        (!self.shared && self.started == started_now).then(|| Sample {
            bytes: start.saturating_sub(low),
            cold: self.cold,
        })
    }
}

impl State {
    /// What the admitted builds other than `own` are still expected to write.
    pub(super) fn reserved_by_others(&self, own: Option<&FlightKey>, free: u64) -> u64 {
        self.reservations
            .iter()
            .filter(|(key, _)| Some(*key) != own)
            .map(|(_, reservation)| reservation.remaining(free))
            .sum()
    }

    /// Whether a build other than `own` is running, not waiting for room, so that its end or
    /// cleanup could free space.
    pub(super) fn others_running(&self, own: Option<&FlightKey>) -> bool {
        self.flights
            .keys()
            .any(|key| Some(key) != own && !self.waiting_for_room.contains(key))
    }

    /// Admits `key`'s build with `estimate`, reading `free` bytes on the volume at `root`.
    pub(super) fn reserve(
        &mut self,
        key: &FlightKey,
        estimate: Estimate,
        root: PathBuf,
        free: Option<u64>,
        cold: bool,
    ) {
        self.waiting_for_room.remove(key);
        let shared = self.others_running(Some(key));
        for other in self.reservations.values_mut() {
            other.shared = true;
        }
        let reservation = Reservation {
            bytes: estimate.bytes,
            root,
            start_free: free,
            low_free: free,
            started: self.started,
            shared,
            cold,
        };
        self.reservations.insert(key.clone(), reservation);
    }

    /// Ends `key`'s claim on the volume, returning the growth to remember when `built`.
    pub(super) fn release_room(&mut self, key: &FlightKey, built: bool) -> Option<Sample> {
        self.waiting_for_room.remove(key);
        let reservation = self.reservations.remove(key)?;
        built.then(|| reservation.growth(self.started)).flatten()
    }
}

impl BuildManager {
    /// The estimate for `key`'s build, with `fallback` for a product with too few measurements.
    /// `present` says whether the product's outputs are already in the tree (`None` for an
    /// express build): a build without them is cold, and one with them reserves the
    /// fallback divided by [`WARM_FALLBACK_SHARE`].
    pub(super) fn estimate(
        state: &State,
        key: Option<&FlightKey>,
        present: Option<bool>,
        fallback: u64,
    ) -> Estimate {
        let cold = present == Some(false);
        let fallback = if present == Some(true) {
            fallback / WARM_FALLBACK_SHARE
        } else {
            fallback
        };
        let samples = key
            .and_then(|(request, _)| state.growth.get(&request.product))
            .map_or(&[][..], Vec::as_slice);
        estimate(samples, cold, fallback)
    }

    /// Runs `build` while a thread reads the free space under `key`'s reservation every
    /// [`RECHECK`], and reads it once more after, so that the reservation's low mark covers
    /// scratch space the build deleted before it ended.
    pub(super) fn measuring<T>(&self, key: &FlightKey, build: impl FnOnce() -> T) -> T {
        let root = lock(&self.state)
            .reservations
            .get(key)
            .filter(|reservation| reservation.start_free.is_some())
            .map(|reservation| reservation.root.clone());
        let Some(root) = root else {
            return build();
        };
        let probe = self.probe();
        let done = Done::default();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.wait(RECHECK) {
                    self.observe(key, probe.available(&root));
                }
            });
            // Ends the sampler even if the build panics, so the scope can join it.
            let _finish = FinishOnDrop(&done);
            build()
        });
        self.observe(key, probe.available(&root));
        result
    }

    fn observe(&self, key: &FlightKey, free: Option<u64>) {
        let mut state = lock(&self.state);
        if let (Some(reservation), Some(free)) = (state.reservations.get_mut(key), free) {
            reservation.low_free = Some(reservation.low_free.map_or(free, |low| low.min(free)));
        }
    }

    /// Remembers `sample` for `request`'s product, in memory and in the local database.
    pub(super) fn remember_growth(&self, state: &mut State, request: &Request, sample: Sample) {
        let samples = state.growth.entry(request.product.clone()).or_default();
        samples.push(sample);
        let keep = usize::try_from(ignite_store::local::build_growth::KEEP).unwrap_or(RECENT);
        if samples.len() > keep {
            samples.drain(..samples.len() - keep);
        }
        self.store_growth(request, sample);
    }
}

/// A flag the sampler waits on, set when the build ends.
#[derive(Default)]
struct Done {
    finished: Mutex<bool>,
    signal: Condvar,
}

impl Done {
    /// Waits up to `how_long`, returning whether the build has ended.
    fn wait(&self, how_long: std::time::Duration) -> bool {
        let finished = lock(&self.finished);
        if *finished {
            return true;
        }
        *self
            .signal
            .wait_timeout(finished, how_long)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }
}

struct FinishOnDrop<'a>(&'a Done);

impl Drop for FinishOnDrop<'_> {
    fn drop(&mut self) {
        *lock(&self.0.finished) = true;
        self.0.signal.notify_all();
    }
}

/// Decimal gigabytes with one decimal place, for messages.
pub(super) fn gb(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let gb = bytes as f64 / BYTES_PER_GB as f64;
    format!("{gb:.1}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = BYTES_PER_GB;

    fn samples(list: &[(u64, bool)]) -> Vec<Sample> {
        list.iter()
            .map(|&(gb, cold)| Sample {
                bytes: gb * GB,
                cold,
            })
            .collect()
    }

    #[test]
    fn too_few_measurements_use_the_fallback() {
        let fallback = 27 * GB;
        assert_eq!(estimate(&[], false, fallback).bytes, fallback);
        assert_eq!(
            estimate(&samples(&[(4, true)]), false, fallback).bytes,
            fallback
        );
        // Warm measurements say nothing about a cold build.
        let warm = samples(&[(1, false), (1, false), (1, false)]);
        assert_eq!(estimate(&warm, true, fallback).measured, None);
    }

    #[test]
    fn the_estimate_is_the_recent_high_water_mark_with_a_margin_and_a_floor() {
        let list = samples(&[
            (40, true),
            (8, true),
            (4, false),
            (6, false),
            (2, false),
            (3, false),
        ]);
        // The 40 GB build is older than the five most recent.
        let warm = estimate(&list, false, 27 * GB);
        assert_eq!(warm.measured, Some(8 * GB));
        assert_eq!(warm.bytes, 10 * GB);
        assert_eq!(estimate(&list, true, 27 * GB).measured, Some(40 * GB));
        let tiny = estimate(&samples(&[(0, false), (1, false)]), false, 27 * GB);
        assert_eq!(tiny.bytes, FLOOR);
    }
}
