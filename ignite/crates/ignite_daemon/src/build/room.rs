//! Waiting for a build slot and for free space on the volume holding the trees.

use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::path::Path;
#[cfg(test)]
use std::sync::Arc;
use std::time::Duration;

use ignite_core::capacity::BYTES_PER_GB;
use ignite_core::fleet::DEFAULT_TREE_CEILING_GB;
use ignite_core::ids::TreeId;
use ignite_core::protocol::host::ExpressBuildStage;
use ignite_core::traits::{BuildResult, Error, Result};

use super::flight::{FlightGuard, STOP_RECHECK};
use super::growth::{Estimate, FlightKey, gb};
use super::{BuildManager, NOT_STARTED, Plan};
use crate::trees::{
    BuildSlot, CommandOwner, SharedCommandLock, Trees, ceiling_bytes, command_lock, volume_space,
};

const DISK_WAIT: &str = "disk space:";
pub(super) const RECHECK: Duration = Duration::from_secs(10);

/// The available bytes on the tree volume and a way to wait.
pub trait DiskRoom: Send + Sync {
    fn available(&self, root: &Path) -> Option<u64>;
    fn pause(&self, how_long: Duration);
}

/// A build slot and the shared tree lock that excludes cleanup until the result is recorded.
pub(super) struct PreparedBuild {
    _slot: BuildSlot,
    _command_lock: SharedCommandLock,
}

pub(super) struct NativeRoom;

impl DiskRoom for NativeRoom {
    fn available(&self, root: &Path) -> Option<u64> {
        volume_space(root).map(|disk| disk.available)
    }

    fn pause(&self, how_long: Duration) {
        std::thread::sleep(how_long);
    }
}

impl BuildManager {
    /// Separate build outputs that a cloud checkout may discard under disk pressure.
    pub(crate) fn with_room_outputs(mut self, outputs: BTreeMap<String, Vec<String>>) -> Self {
        self.room_outputs = outputs;
        self
    }

    /// A room probe for tests. The live manager reads the tree root from the fleet notice.
    #[cfg(test)]
    #[must_use]
    pub fn with_room(mut self, room: Arc<dyn DiskRoom>) -> Self {
        self.room = Some(room);
        self
    }

    /// Puts a build of another tree in flight for tests, standing for a build whose end or
    /// cleanup could free space, so that a build on a short disk waits.
    #[cfg(test)]
    pub(crate) fn hold_other_build(&self) {
        let request = super::Request {
            tree: TreeId::new("tree-held").unwrap(),
            product: "held".to_owned(),
            packages: Vec::new(),
        };
        let hash = ignite_core::ids::InputHash::new("e".repeat(64)).unwrap();
        super::lock(&self.state).flights.insert(
            (request, hash),
            Arc::new(super::flight::Flight::new(Vec::new(), None, None)),
        );
    }

    /// Ends the build that [`Self::hold_other_build`] put in flight.
    #[cfg(test)]
    pub(crate) fn end_other_build(&self) {
        super::lock(&self.state)
            .flights
            .retain(|(request, _), _| request.product != "held");
    }

    /// Records measured cold builds of `product` that added `bytes` each, for tests.
    #[cfg(test)]
    pub(crate) fn seed_growth(&self, product: &str, bytes: &[u64]) {
        let samples = bytes
            .iter()
            .map(|&bytes| super::growth::Sample { bytes, cold: true });
        super::lock(&self.state)
            .growth
            .entry(product.to_owned())
            .or_default()
            .extend(samples);
    }

    /// The bytes each recorded measurement of `product` says its build added, for tests.
    #[cfg(test)]
    pub(crate) fn growth_of(&self, product: &str) -> Vec<u64> {
        super::lock(&self.state)
            .growth
            .get(product)
            .map(|samples| samples.iter().map(|sample| sample.bytes).collect())
            .unwrap_or_default()
    }

    /// How many builds in flight wait for room, for tests.
    #[cfg(test)]
    pub(crate) fn waiting_for_room(&self) -> usize {
        super::lock(&self.state).waiting_for_room.len()
    }

    /// The bytes all admitted builds hold in reserve, for tests.
    #[cfg(test)]
    pub(crate) fn reserved_bytes(&self) -> u64 {
        super::lock(&self.state).reserved_by_others(None, u64::MAX)
    }

    pub(super) fn stopped_waiting(&self, plan: &Plan, blocker: Option<&str>) -> BuildResult {
        let blocker = blocker.map_or_else(String::new, |blocker| {
            format!(" after waiting for {blocker}")
        });
        self.failure(
            &plan.request.product,
            &format!(
                "{NOT_STARTED}stopped waiting to build {} in {}{blocker}: its work was asked to stop or has ended",
                plan.request.product, plan.request.tree
            ),
        )
    }

    pub(super) fn tracks_compiled_outputs(&self, plan: &Plan) -> bool {
        plan.product.uses_build_slot()
            || self
                .tree_control
                .get()
                .and_then(crate::trees::TreeBuildControl::trees)
                .is_some_and(|trees| {
                    plan.product
                        .outputs
                        .iter()
                        .any(|dir| trees.is_compiled_output(Path::new(dir)))
                })
    }

    /// Disk and slot waits happen before the launcher asks for cores.
    pub(super) fn prepare_space(
        &self,
        plan: &Plan,
        flight: &FlightGuard<'_>,
        stopped: &dyn Fn() -> bool,
    ) -> std::result::Result<Option<PreparedBuild>, BuildResult> {
        let trees = self
            .tree_control
            .get()
            .and_then(crate::trees::TreeBuildControl::trees);
        let key = (plan.request.clone(), plan.hash.clone());
        let result = match trees.as_ref() {
            Some(trees) if self.tracks_compiled_outputs(plan) => self
                .prepare_compiled(
                    trees,
                    &plan.request.tree,
                    &plan.product.outputs,
                    Some(flight.command_owner()),
                    Some(&key),
                    stopped,
                )
                .map(Some),
            _ if self.room.is_some() => self
                .wait_for_room(
                    None,
                    &plan.request.tree,
                    Some(&key),
                    || {
                        (
                            plan.path.clone(),
                            u64::from(DEFAULT_TREE_CEILING_GB) * BYTES_PER_GB / 2,
                        )
                    },
                    stopped,
                )
                .map(|()| None),
            _ => Ok(None),
        };
        result
            .map_err(|error| self.failure(&plan.request.product, &format!("{NOT_STARTED}{error}")))
    }

    fn prepare_compiled(
        &self,
        trees: &Trees,
        tree: &TreeId,
        outputs: &[String],
        owner: Option<CommandOwner>,
        own: Option<&FlightKey>,
        stopped: &dyn Fn() -> bool,
    ) -> Result<PreparedBuild> {
        let slot = Self::wait_for_slot(trees, tree, outputs, stopped)?;
        let (_, settings) = trees.build_volume();
        trees.prepare_build(tree, ceiling_bytes(&settings), stopped)?;
        let path = trees
            .path(tree)
            .ok_or_else(|| Error::NotFound(format!("build tree {tree}")))?;
        self.wait_for_room(
            Some((trees, outputs)),
            tree,
            own,
            || {
                let (_, settings) = trees.build_volume();
                (path.clone(), ceiling_bytes(&settings) / 2)
            },
            stopped,
        )?;
        let lock = shared_build_lock(&path, tree, stopped)?;
        Ok(PreparedBuild {
            _slot: slot,
            _command_lock: trees.hold_command_lock(&path, lock, owner),
        })
    }

    fn wait_for_slot(
        trees: &Trees,
        tree: &TreeId,
        outputs: &[String],
        stopped: &dyn Fn() -> bool,
    ) -> Result<BuildSlot> {
        let mut waiting = None;
        while !stopped() {
            if let Some(slot) = trees.take_build_slot(tree, outputs, true)? {
                return Ok(slot);
            }
            waiting
                .get_or_insert_with(|| crate::steps::waiting(format!("a build slot for {tree}")));
            std::thread::sleep(STOP_RECHECK);
        }
        Err(Error::Conflict(format!(
            "stopped waiting for a build slot in {tree}"
        )))
    }

    pub(super) fn express_space(
        &self,
        path: &Path,
        output: &Path,
        stage: ExpressBuildStage,
    ) -> Result<()> {
        let Some(trees) = self
            .tree_control
            .get()
            .and_then(crate::trees::TreeBuildControl::trees)
        else {
            return Ok(());
        };
        let Some(tree) = trees.tree_at(path) else {
            return Ok(());
        };
        if trees.path(&tree).as_deref() != Some(path) || !trees.is_compiled_output(output) {
            return Ok(());
        }
        match stage {
            ExpressBuildStage::Prepare => {
                let activity = crate::steps::current();
                let cancelled = || {
                    activity
                        .as_ref()
                        .is_some_and(|activity| activity.cancelled())
                };
                let _slot = self.prepare_compiled(&trees, &tree, &[], None, None, &cancelled)?;
                if cancelled() {
                    return Err(Error::Conflict(format!(
                        "the express build in {tree} was stopped"
                    )));
                }
                // The runner is in the verb process. An output directory keeps its slot
                // between this reply and the runner starting Cargo.
                Trees::create_build_output(&tree, path, output)?;
            }
            ExpressBuildStage::Passed => {
                trees.measure_build(&tree, Some(path.join(output).join("express.log")));
            }
            ExpressBuildStage::Failed => trees.measure_build(&tree, None),
        }
        Ok(())
    }

    /// The probe of the tree volume's free space.
    pub(super) fn probe(&self) -> &dyn DiskRoom {
        self.room.as_deref().unwrap_or(&NativeRoom)
    }

    /// Waits until the tree volume has room for the build, so that it does not start and then
    /// fail with `ENOSPC` partway through, and reserves that room until its flight ends.
    ///
    /// The build needs its estimate (see `growth`) free beyond what the other admitted builds
    /// are still expected to write; `volume` gives the volume's root and the fallback estimate,
    /// half the tree ceiling. Room comes back only when another build ends or cleans its tree,
    /// so the build waits only while some other build is running and not itself waiting for
    /// room. Two builds that wait for room therefore never wait for each other. With nothing
    /// that could free space, a build starts at once: in a cloud container the one tree's outputs
    /// sit under the ceiling and nothing else builds, so waiting there would never end. The one
    /// exception is a build whose measured growth alone exceeds the free space after cleanup.
    /// A cloud checkout can also discard configured outputs to make room for that build. The
    /// admission decision always uses a fresh reading from the checkout's volume.
    ///
    /// `own` is the waiting build's flight, `None` for an express build, which runs in the verb's
    /// process and so reserves nothing.
    fn wait_for_room(
        &self,
        cleanup: Option<(&Trees, &[String])>,
        tree: &TreeId,
        own: Option<&FlightKey>,
        volume: impl Fn() -> (std::path::PathBuf, u64),
        stopped: &dyn Fn() -> bool,
    ) -> Result<()> {
        let probe = self.probe();
        let product = own.map_or("the express build", |(request, _)| request.product.as_str());
        let cold = own.is_some_and(|(request, _)| !self.outputs_present(&request.tree, product));
        let mut waiting = None;
        let mut reclaimed = false;
        let mut discarded = false;
        let result = loop {
            if stopped() {
                break Err(Error::Conflict(format!(
                    "stopped waiting for disk space to build in {tree}"
                )));
            }
            let (root, fallback) = volume();
            let free = probe.available(&root);
            crate::steps::waited::observe_free_bytes(free);
            let mut state = super::lock(&self.state);
            let estimate = Self::estimate(&state, own, cold, fallback);
            let Some(free) = free else {
                if let Some(own) = own {
                    state.reserve(own, estimate, root, None, cold);
                }
                break Ok(());
            };
            let reserved = state.reserved_by_others(own, free);
            let needed = estimate.bytes.saturating_add(reserved);
            let admit = |state: &mut super::State| {
                if let Some(own) = own {
                    state.reserve(own, estimate, root.clone(), Some(free), cold);
                }
            };
            if free >= needed {
                admit(&mut state);
                break Ok(());
            }
            let source = estimate.measured.map_or_else(
                || "half the tree ceiling".to_owned(),
                |_| format!("what {product} has recently needed"),
            );
            if !state.others_running(own) {
                if !reclaimed && let Some((trees, _)) = cleanup {
                    reclaimed = true;
                    let deficit = needed.saturating_sub(free);
                    drop(state);
                    if let Err(error) = trees.reclaim_for_room(tree, deficit) {
                        eprintln!("ignite: could not reclaim outputs in {tree}: {error}");
                    }
                    continue;
                }
                if let Some(measured) = estimate.measured.filter(|measured| free < *measured) {
                    if !discarded
                        && let Some((trees, requested)) = cleanup
                        && let Some(outputs) = self.room_outputs.get(product)
                    {
                        discarded = true;
                        drop(state);
                        let enough = || probe.available(&root).is_none_or(|free| free >= needed);
                        if let Err(error) =
                            trees.discard_for_room(tree, outputs, requested, enough, stopped)
                        {
                            eprintln!("ignite: could not discard outputs in {tree}: {error}");
                        }
                        continue;
                    }
                    break Err(shortfall(tree, product, &root, free, measured));
                }
                eprintln!(
                    "ignite: {tree} builds {product} with {} GB free, under the {} GB it may \
                     need ({source}), because no other build on this machine could free space",
                    gb(free),
                    gb(estimate.bytes),
                );
                admit(&mut state);
                break Ok(());
            }
            if let Some(own) = own {
                state.waiting_for_room.insert(own.clone());
            }
            drop(state);
            waiting
                .get_or_insert_with(|| disk_wait(tree, product, free, estimate, reserved, &source));
            let mut paused = Duration::ZERO;
            while paused < RECHECK && !stopped() {
                probe.pause(STOP_RECHECK);
                paused += STOP_RECHECK;
            }
        };
        if result.is_err()
            && let Some(own) = own
        {
            super::lock(&self.state).waiting_for_room.remove(own);
        }
        result
    }
}

fn shortfall(tree: &TreeId, product: &str, volume: &Path, free: u64, measured: u64) -> Error {
    Error::Conflict(format!(
        "{product} in {tree} needs {} GB free, the most its recent builds on \
         this machine added to the volume at {}, but only {} GB is free and no \
         other build here could free space: free {} GB more on that volume or \
         give the machine a larger disk",
        gb(measured),
        volume.display(),
        gb(free),
        gb(measured - free),
    ))
}

fn disk_wait(
    tree: &TreeId,
    product: &str,
    free: u64,
    estimate: Estimate,
    reserved: u64,
    source: &str,
) -> crate::steps::Waiting {
    crate::steps::waited::disk_admission(
        product,
        free,
        estimate.bytes,
        reserved,
        estimate.measured,
    );
    let reason = format!(
        "{DISK_WAIT} {} GB free, under the {} GB {product} may need ({source}) \
         plus {} GB that running builds may still write",
        gb(free),
        gb(estimate.bytes),
        gb(reserved),
    );
    eprintln!("ignite: {tree} waits to build: {reason}");
    crate::steps::waiting(reason)
}

/// Keeps a build's outputs in place through publication of its result. Supervisors
/// also hold this lock while running, so cleanup is excluded across daemon restarts.
fn shared_build_lock(path: &Path, tree: &TreeId, stopped: &dyn Fn() -> bool) -> Result<File> {
    let command_lock = command_lock(path)?;
    let mut waiting = None;
    while !stopped() {
        match command_lock.try_lock_shared() {
            Ok(()) => return Ok(command_lock),
            Err(TryLockError::WouldBlock) => {
                waiting.get_or_insert_with(|| {
                    crate::steps::waiting(format!("the shared tree command lock in {tree}"))
                });
                std::thread::sleep(STOP_RECHECK);
            }
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
    }
    Err(Error::Conflict(format!(
        "stopped waiting for the shared tree command lock in {tree}"
    )))
}
