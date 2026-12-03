//! Waiting for a build slot and for free space on the volume holding the trees.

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
use super::{BuildManager, NOT_STARTED, Plan, Request};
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
        let request = Request {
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
        let result = match trees.as_ref() {
            Some(trees) if self.tracks_compiled_outputs(plan) => self
                .prepare_compiled(
                    trees,
                    &plan.request.tree,
                    &plan.product.outputs,
                    Some(flight.command_owner()),
                    Some(&plan.request),
                    stopped,
                )
                .map(Some),
            _ if self.room.is_some() => self
                .wait_for_room(
                    &plan.request.tree,
                    Some(&plan.request),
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
        own: Option<&Request>,
        stopped: &dyn Fn() -> bool,
    ) -> Result<PreparedBuild> {
        let slot = Self::wait_for_slot(trees, tree, outputs, stopped)?;
        let (_, settings) = trees.build_volume();
        trees.prepare_build(tree, ceiling_bytes(&settings), stopped)?;
        self.wait_for_room(
            tree,
            own,
            || {
                let (root, settings) = trees.build_volume();
                (root, ceiling_bytes(&settings) / 2)
            },
            stopped,
        )?;
        let path = trees
            .path(tree)
            .ok_or_else(|| Error::NotFound(format!("build tree {tree}")))?;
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

    /// Waits while the tree volume has less than half the tree ceiling free, so that a build
    /// does not start and then fail with `ENOSPC` partway through. Space comes back only when
    /// another build ends or cleans its tree under the ceiling, so the wait lasts only while some
    /// other build is running. A build alone on its machine starts at once: in a cloud container,
    /// the one tree's outputs sit under the ceiling and nothing else builds, so waiting there
    /// would never end. `own` is the waiting build's request, which is already in flight.
    fn wait_for_room(
        &self,
        tree: &TreeId,
        own: Option<&Request>,
        volume: impl Fn() -> (std::path::PathBuf, u64),
        stopped: &dyn Fn() -> bool,
    ) -> Result<()> {
        let probe = self.room.as_deref().unwrap_or(&NativeRoom);
        let mut waiting = None;
        loop {
            let (root, minimum) = volume();
            let Some(free) = probe.available(&root).filter(|free| *free < minimum) else {
                return Ok(());
            };
            if !self.others_building(own) {
                eprintln!(
                    "ignite: {tree} builds with {} GB free, under half the tree ceiling ({} GB), \
                     because no other build on this machine could free space",
                    free / BYTES_PER_GB,
                    minimum / BYTES_PER_GB
                );
                return Ok(());
            }
            if waiting.is_none() {
                let reason = format!(
                    "{DISK_WAIT} {} GB free, under half the tree ceiling ({} GB)",
                    free / BYTES_PER_GB,
                    minimum / BYTES_PER_GB
                );
                eprintln!("ignite: {tree} waits to build: {reason}");
                waiting = Some(crate::steps::waiting(reason));
            }
            let mut paused = Duration::ZERO;
            while paused < RECHECK {
                if stopped() {
                    return Err(Error::Conflict(format!(
                        "stopped waiting for disk space to build in {tree}"
                    )));
                }
                probe.pause(STOP_RECHECK);
                paused += STOP_RECHECK;
            }
        }
    }
}

impl BuildManager {
    /// Whether a build other than `own` is running on this machine.
    fn others_building(&self, own: Option<&Request>) -> bool {
        super::lock(&self.state)
            .flights
            .keys()
            .any(|(request, _)| Some(request) != own)
    }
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
