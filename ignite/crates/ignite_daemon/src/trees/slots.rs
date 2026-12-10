//! Count trees with compiled outputs and reserve a slot before a build or seed can write them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Weak, mpsc};
use std::thread;

use ignite_core::capacity::BYTES_PER_GB;
use ignite_core::fleet::{FleetNotice, TreeSettings, TreeSpace};
use ignite_core::ids::{TicketId, TreeId};
use ignite_core::time::Timestamp;
use ignite_core::traits::{Error, Result};
use ignite_os::Native;
use ignite_os::occupants::{Occupant, Occupants as _};
use ignite_os::system::{DiskSpace, disk_space};
use ignite_store::local::{rows, trees as store};

use super::{Inner, Kind, Locked, Seeding, Trees, disk, store_error};
use crate::supervise::Run;

mod commands;
mod evict;
mod freeze;
mod occupancy;

pub(crate) use occupancy::caller_processes;
use occupancy::describe_occupant;

pub(crate) use commands::{CommandOwner, SharedCommandLock};
pub(crate) use freeze::{FreezeNotice, hub_freeze_notice};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BuildSlots {
    pub total: u32,
    pub free: u32,
}

impl std::fmt::Display for BuildSlots {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} build slots, {} free", self.total, self.free)
    }
}

#[derive(Default)]
pub(super) struct BuildSpace {
    /// Output directories declared in a tree's own manifest can differ from the daemon's.
    outputs: BTreeMap<TreeId, BTreeSet<String>>,
    active: BTreeMap<TreeId, usize>,
    measuring: BTreeMap<TreeId, mpsc::Receiver<disk::Measurement>>,
    reclaiming: bool,
    last_cleanup: Option<(Timestamp, String)>,
    legacy_commands: Vec<(PathBuf, Run)>,
    commands: commands::CommandOwners,
    freeze_notice: Option<FreezeNotice>,
}

#[derive(Clone)]
pub(crate) struct TreeBuildControl(Weak<Inner>);

impl TreeBuildControl {
    pub(crate) fn trees(&self) -> Option<Trees> {
        self.0.upgrade().map(|inner| Trees { inner })
    }
}

/// An empty tree counts as occupied while a build or seed may create its build directories.
/// Once the last writer leaves, the directories on disk are the record of its slot.
pub(crate) struct BuildSlot {
    trees: Trees,
    tree: TreeId,
}

impl Drop for BuildSlot {
    fn drop(&mut self) {
        let mut locked = self.trees.lock();
        if let Some(count) = locked.build_space.active.get_mut(&self.tree) {
            *count -= 1;
            if *count == 0 {
                locked.build_space.active.remove(&self.tree);
            }
        }
    }
}

pub(crate) fn volume_space(root: &Path) -> Option<DiskSpace> {
    let path = root.ancestors().find(|path| path.is_dir())?;
    disk_space(path).ok()
}

pub(crate) fn ceiling_bytes(settings: &TreeSettings) -> u64 {
    u64::from(settings.tree_ceiling_gb.max(1)) * BYTES_PER_GB
}

pub(crate) fn slot_count(settings: &TreeSettings, disk: Option<DiskSpace>) -> u32 {
    let space = match settings.tree_space_gb {
        Some(TreeSpace::Gigabytes(gb)) => u64::from(gb) * BYTES_PER_GB,
        Some(TreeSpace::Automatic(_)) | None => disk.map_or(0, |disk| disk.total),
    };
    u32::try_from((space / ceiling_bytes(settings)).max(1)).unwrap_or(u32::MAX)
}

fn configured_slots(root: &Path, settings: &TreeSettings) -> u32 {
    let disk = match settings.tree_space_gb {
        Some(TreeSpace::Gigabytes(_)) => None,
        _ => volume_space(root),
    };
    slot_count(settings, disk)
}

/// Leave one slot for tip verification and foreground landing gates. A machine with
/// only one slot shares it, so ticket work can still build there.
fn ordinary_limit(total: u32) -> u32 {
    total.saturating_sub(1).max(1)
}

fn uses_ordinary_slot(row: &rows::Tree) -> bool {
    row.kind == Kind::Ticket.as_str() || row.ticket.as_deref() == Some(crate::idle::LANDING_HOLDER)
}

/// The lock stays beside the checkout, so an output cleanup or a reset cannot unlink it.
/// A supervisor holds it shared until its command exits, including over daemon restarts.
pub(crate) fn command_lock(tree: &Path) -> io::Result<File> {
    let name = tree
        .file_name()
        .ok_or_else(|| io::Error::other("tree has no name"))?;
    let mut lock = std::ffi::OsString::from(".");
    lock.push(name);
    lock.push(".commands.lock");
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(tree.with_file_name(lock))
}

pub(super) fn try_exclusive(path: &Path) -> io::Result<Option<File>> {
    let lock = command_lock(path)?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

/// Tell a check that obtained its products before they were changed to verify them again
/// before running. The exclusive lock orders each change against commands using the products.
pub(super) fn invalidate_artifacts(lock: &mut File) -> io::Result<()> {
    lock.seek(SeekFrom::End(0))?;
    lock.write_all(b"x")
}

impl Trees {
    /// Commands across the first restart still run under their original supervisor.
    pub(crate) fn remember_supervised_commands(&self, runs: &[Run]) {
        let mut legacy = Vec::new();
        for run in runs {
            if let Some(spec) = run.spec() {
                if spec.tree_path.is_some() {
                    self.remember_supervised_command(run, &spec);
                } else if run.is_running() {
                    legacy.push((spec.cwd, run.clone()));
                }
            }
        }
        self.lock().build_space.legacy_commands = legacy;
    }

    pub(super) fn legacy_command_in(locked: &Locked, tree: &Path) -> bool {
        Self::legacy_command(locked, tree).is_some()
    }

    pub(super) fn has_build_slot(locked: &Locked, tree: &TreeId) -> bool {
        locked.build_space.active.contains_key(tree)
    }

    fn legacy_command<'a>(locked: &'a Locked, tree: &Path) -> Option<&'a Run> {
        locked
            .build_space
            .legacy_commands
            .iter()
            .find(|(cwd, run)| cwd.starts_with(tree) && run.is_running())
            .map(|(_, run)| run)
    }

    pub(super) fn tree_processes_clear(&self, tree: &TreeId, path: &Path) -> io::Result<bool> {
        Ok(self.tree_occupants(tree, path)?.is_empty())
    }

    fn tree_occupants(&self, tree: &TreeId, path: &Path) -> io::Result<Vec<Occupant>> {
        if !path.exists() {
            return Ok(Vec::new());
        }
        let mut spared = caller_processes(None);
        for activity in self.inner.steps.in_tree(tree, path) {
            spared.extend(activity.work().caller_processes);
        }
        if let Some(current) = crate::steps::current() {
            spared.extend(current.work().caller_processes);
        }
        let ignite = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.file_name().map(ToOwned::to_owned));
        let machine = occupancy::Machine {
            parent: &|pid| Native.parent(pid),
            group: &|pid| Native.group(pid),
            client: &|occupant| {
                let name = occupant.executable.as_deref().and_then(Path::file_name);
                ignite.is_some() && name == ignite.as_deref()
            },
            own_group: Native.group(std::process::id()),
        };
        let canonical = ignite_os::paths::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        Ok(occupancy::blocking(
            &canonical,
            Native.occupants(path)?,
            spared,
            &machine,
        ))
    }

    pub(crate) fn build_service(&self) -> std::sync::Arc<dyn ignite_core::traits::Builds> {
        self.inner.builds.clone()
    }

    pub(crate) fn build_control(&self) -> TreeBuildControl {
        TreeBuildControl(std::sync::Arc::downgrade(&self.inner))
    }

    pub(crate) fn fleet_notice(&self) -> Option<FleetNotice> {
        crate::fleet_notice::read(&self.lock().db)
    }

    pub(crate) fn build_volume(&self) -> (PathBuf, TreeSettings) {
        let locked = self.lock();
        (
            self.root_in(&locked.db),
            crate::fleet_notice::read(&locked.db).map_or_else(TreeSettings::default, |n| n.trees),
        )
    }

    pub(crate) fn build_disk_has_room(&self) -> bool {
        let (root, settings) = self.build_volume();
        volume_space(&root).is_none_or(|disk| disk.available >= ceiling_bytes(&settings) / 2)
    }

    pub(super) fn directories(&self, locked: &Locked, row: &rows::Tree) -> Vec<PathBuf> {
        let mut outputs = self.config().compiled_outputs.get().as_ref().clone();
        if let Ok(tree) = disk::id_of(row)
            && let Some(known) = locked.build_space.outputs.get(&tree)
        {
            outputs.extend(known.iter().cloned());
        }
        disk::directories(Path::new(&row.path), &outputs)
    }

    pub(super) fn occupied(&self, locked: &Locked, row: &rows::Tree) -> bool {
        disk::id_of(row).is_ok_and(|id| locked.build_space.active.contains_key(&id))
            || self
                .directories(locked, row)
                .iter()
                .any(|dir| fs::symlink_metadata(dir).is_ok())
    }

    pub(crate) fn build_slots(&self) -> BuildSlots {
        self.slot_availability().0
    }

    pub(super) fn slot_availability(&self) -> (BuildSlots, u32, BTreeSet<TicketId>) {
        let locked = self.lock();
        let total = self.configured_slots(&locked);
        let mut holders = BTreeSet::new();
        let (free, ordinary_free) = store::all(&locked.db).map_or((0, 0), |rows| {
            let mut unavailable = 0_u32;
            let mut ordinary_unavailable = 0_u32;
            for row in rows {
                if self.occupied(&locked, &row) && !Self::reclaimable(&locked, &row) {
                    unavailable = unavailable.saturating_add(1);
                    if uses_ordinary_slot(&row) {
                        ordinary_unavailable = ordinary_unavailable.saturating_add(1);
                    }
                    if row.kind == Kind::Ticket.as_str()
                        && let Some(ticket) = row.ticket.and_then(|id| TicketId::new(id).ok())
                    {
                        holders.insert(ticket);
                    }
                }
            }
            let free = total.saturating_sub(unavailable);
            (
                free,
                free.min(ordinary_limit(total).saturating_sub(ordinary_unavailable)),
            )
        });
        (BuildSlots { total, free }, ordinary_free, holders)
    }

    fn configured_slots(&self, locked: &Locked) -> u32 {
        let root = self.root_in(&locked.db);
        let settings =
            crate::fleet_notice::read(&locked.db).map_or_else(TreeSettings::default, |n| n.trees);
        configured_slots(&root, &settings)
    }

    /// Idle work can adopt a warm landing tree only if doing so keeps its slot within the
    /// ordinary limit. Cold idle leases are checked when they first ask to build.
    pub(super) fn idle_can_take_slot(&self, locked: &Locked, rows: &[rows::Tree]) -> bool {
        let total = self.configured_slots(locked);
        rows.iter()
            .filter(|row| uses_ordinary_slot(row) && self.occupied(locked, row))
            .count()
            < ordinary_limit(total) as usize
    }

    pub(super) fn build_directories(&self) -> Result<Vec<Vec<PathBuf>>> {
        let locked = self.lock();
        let rows = store::all(&locked.db).map_err(|error| store_error(&error))?;
        Ok(rows
            .iter()
            .filter(|row| self.occupied(&locked, row))
            .map(|row| self.directories(&locked, row))
            .collect())
    }

    pub(crate) fn is_compiled_output(&self, output: &Path) -> bool {
        self.config()
            .compiled_outputs
            .get()
            .iter()
            .any(|dir| Path::new(dir) == output)
    }

    pub(crate) fn create_build_output(tree: &TreeId, path: &Path, output: &Path) -> Result<()> {
        let dirs = disk::directories(
            path,
            &BTreeSet::from([output.to_string_lossy().into_owned()]),
        );
        let Some(dir) = dirs.first() else {
            return Err(Error::Invalid(format!(
                "unsafe output path in {tree}: {}",
                output.display()
            )));
        };
        if fs::symlink_metadata(dir).is_ok_and(|meta| !meta.is_dir()) {
            return Err(Error::Invalid(format!(
                "{} is not a build directory",
                dir.display()
            )));
        }
        fs::create_dir_all(dir)?;
        Ok(())
    }

    pub(crate) fn last_build_cleanup(&self) -> Option<String> {
        self.lock()
            .build_space
            .last_cleanup
            .as_ref()
            .map(|(_, text)| text.clone())
    }

    pub(crate) fn last_disk_cleanup_at(&self) -> Option<Timestamp> {
        self.lock()
            .build_space
            .last_cleanup
            .as_ref()
            .map(|&(at, _)| at)
    }

    pub(super) fn reclaimable(locked: &Locked, row: &rows::Tree) -> bool {
        (row.state == store::State::Free.as_str()
            || super::reset::is_unheld_lease(row, &locked.vanished))
            && !disk::id_of(row).is_ok_and(|id| locked.build_space.active.contains_key(&id))
            && !Seeding::involves(Path::new(&row.path))
            && !Self::legacy_command_in(locked, Path::new(&row.path))
    }

    /// Reserves an existing or empty slot. A speculative seed does not evict a donor.
    /// An actual build may clear the oldest available holder. The store reserves that
    /// tree through deletion, and other requests still count its slot until deletion ends.
    pub(crate) fn take_build_slot(
        &self,
        tree: &TreeId,
        outputs: &[String],
        evict: bool,
    ) -> Result<Option<BuildSlot>> {
        let (root, settings) = self.build_volume();
        let total = configured_slots(&root, &settings);
        self.take_slot(tree, outputs, evict, total)
    }

    pub(super) fn take_slot(
        &self,
        tree: &TreeId,
        outputs: &[String],
        evict: bool,
        total: u32,
    ) -> Result<Option<BuildSlot>> {
        loop {
            let candidate = {
                let mut locked = self.lock();
                let mut rows = store::all(&locked.db).map_err(|error| store_error(&error))?;
                let row = rows
                    .iter()
                    .find(|row| row.id == tree.as_str())
                    .ok_or_else(|| Error::NotFound(format!("build tree {tree}")))?;
                if ![
                    store::State::Leased,
                    store::State::Landing,
                    store::State::Prebuilding,
                ]
                .iter()
                .any(|state| row.state == state.as_str())
                {
                    return Err(Error::Conflict(format!(
                        "build tree {tree} is {}",
                        row.state
                    )));
                }
                locked
                    .build_space
                    .outputs
                    .entry(tree.clone())
                    .or_default()
                    .extend(outputs.iter().cloned());
                let held = self.occupied(&locked, row);
                // A ticket the emergency lets land may also take the reserved slot (`freeze`).
                let urgent = self.may_land_in_emergency(&locked, row);
                let ordinary = uses_ordinary_slot(row) && !urgent;
                let ticket = row.ticket.clone().unwrap_or_default();
                rows.retain(|row| self.occupied(&locked, row));
                let ordinary_full = ordinary
                    && rows.iter().filter(|row| uses_ordinary_slot(row)).count()
                        >= ordinary_limit(total) as usize;
                if held
                    || (!locked.build_space.reclaiming
                        && !ordinary_full
                        && rows.len() < total as usize)
                {
                    *locked.build_space.active.entry(tree.clone()).or_default() += 1;
                    return Ok(Some(BuildSlot {
                        trees: self.clone(),
                        tree: tree.clone(),
                    }));
                }
                if !evict || locked.build_space.reclaiming {
                    return Ok(None);
                }
                let Some((row, guard)) =
                    self.reclaim_candidate(&locked, &mut rows, ordinary_full)?
                else {
                    if urgent
                        && let Some(frozen) = self.frozen_eviction(&mut locked, &rows, &ticket)?
                    {
                        drop(locked);
                        self.evict_frozen(frozen)?;
                        continue;
                    }
                    return Ok(None);
                };
                let id = disk::id_of(&row)?;
                let unheld = super::reset::is_unheld_lease(&row, &locked.vanished);
                let from = if unheld {
                    store::State::Leased
                } else {
                    store::State::Free
                };
                if !store::transition(
                    &locked.db,
                    &row.id,
                    from,
                    store::State::Resetting,
                    &self.now(),
                )
                .map_err(|error| store_error(&error))?
                {
                    return Ok(None);
                }
                locked.build_space.reclaiming = true;
                locked.build_space.measuring.remove(&id);
                (
                    row.clone(),
                    guard,
                    id,
                    self.directories(&locked, &row),
                    unheld,
                )
            };
            let (row, guard, id, directories, unheld) = candidate;
            self.finish_reclaim(row, guard, &id, &directories, unheld)?;
        }
    }

    /// The free or unheld tree among the occupied `rows` that a build clears for its slot,
    /// locked for the deletion; only an ordinary tree when `ordinary_full`.
    fn reclaim_candidate(
        &self,
        locked: &Locked,
        rows: &mut [rows::Tree],
        ordinary_full: bool,
    ) -> Result<Option<(rows::Tree, File)>> {
        // Evict free ticket and idle trees before landing trees, which tip verification and
        // foreground landings reuse every round.
        rows.sort_by(|a, b| {
            uses_ordinary_slot(b)
                .cmp(&uses_ordinary_slot(a))
                .then_with(|| a.last_used.cmp(&b.last_used))
                .then_with(|| a.id.cmp(&b.id))
        });
        for row in rows.iter().filter(|row| {
            (!ordinary_full || uses_ordinary_slot(row)) && Self::reclaimable(locked, row)
        }) {
            if let Some(guard) = try_exclusive(Path::new(&row.path))?
                && self.tree_processes_clear(&disk::id_of(row)?, Path::new(&row.path))?
            {
                return Ok(Some((row.clone(), guard)));
            }
        }
        Ok(None)
    }

    fn finish_reclaim(
        &self,
        mut row: rows::Tree,
        mut guard: File,
        id: &TreeId,
        directories: &[PathBuf],
        unheld: bool,
    ) -> Result<()> {
        self.inner.builds.forget(id);
        let cleared = invalidate_artifacts(&mut guard).and_then(|()| {
            directories
                .iter()
                .try_for_each(|dir| disk::remove_output(dir))
        });
        if unheld {
            store::State::Free.as_str().clone_into(&mut row.state);
            row.leased_at = None;
            row.branch = None;
            row.owner = None;
            eprintln!("ignite: reclaimed unheld leased tree {id} for a build slot");
        }
        row.built_commit = None;
        drop(guard);
        let restored = self.put_back(&row);
        self.lock().build_space.reclaiming = false;
        restored?;
        cleared?;
        self.report_cleanup(format!("cleared {id}'s build directories for a build slot"));
        Ok(())
    }

    /// The measurement runs after the command, and only a later build in this tree waits for it.
    pub(crate) fn measure_build(&self, tree: &TreeId, output: Option<PathBuf>) {
        let mut locked = self.lock();
        let Ok(Some(row)) = store::get(&locked.db, tree.as_str()) else {
            return;
        };
        let dirs = self.directories(&locked, &row);
        let (send, receive) = mpsc::channel();
        if thread::Builder::new()
            .name(format!("measure-{tree}"))
            .spawn(move || {
                let _ = send.send(disk::Measurement::read(&dirs, output.as_deref()));
            })
            .is_ok()
        {
            locked.build_space.measuring.insert(tree.clone(), receive);
        } else {
            locked.build_space.measuring.remove(tree);
        }
    }

    /// Clean only when the recorded build exceeded the ceiling. On restart (or after a seed)
    /// get a baseline from this tree before writing more output to it.
    pub(crate) fn prepare_build(
        &self,
        tree: &TreeId,
        ceiling: u64,
        stopped: &dyn Fn() -> bool,
    ) -> Result<()> {
        let has_headroom = self.volume_has_headroom(ceiling);
        let size = if has_headroom {
            disk::Size::Private
        } else {
            disk::Size::Logical
        };
        self.prepare_build_with_headroom(tree, ceiling, has_headroom, size, stopped)
    }

    /// Defers cleanup when another command is using the tree and neither the tree nor the
    /// volume is close to its limit, so concurrent builds in one tree and active `ignite run`
    /// commands do not serialize behind an exclusive cleanup lock.
    pub(super) fn prepare_build_with_headroom(
        &self,
        tree: &TreeId,
        ceiling: u64,
        has_headroom: bool,
        size: disk::Size,
        stopped: &dyn Fn() -> bool,
    ) -> Result<()> {
        let (row, dirs, measured) = {
            let mut locked = self.lock();
            let row = store::get(&locked.db, tree.as_str())
                .map_err(|error| store_error(&error))?
                .ok_or_else(|| Error::NotFound(format!("build tree {tree}")))?;
            let dirs = self.directories(&locked, &row);
            (row, dirs, locked.build_space.measuring.remove(tree))
        };
        let measured = if let Some(receiver) = measured {
            loop {
                match receiver.recv_timeout(std::time::Duration::from_millis(250)) {
                    Ok(measurement) if measurement.bytes.is_ok() => break measurement,
                    Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                        break disk::Measurement::read(&dirs, None);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) if stopped() => {
                        self.lock()
                            .build_space
                            .measuring
                            .entry(tree.clone())
                            .or_insert(receiver);
                        return Err(Error::Conflict(format!(
                            "stopped waiting for the size of {tree}'s build outputs"
                        )));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                }
            }
        } else {
            disk::Measurement::read(&dirs, None)
        };
        // Shared blocks can still fill the volume. Keep the logical ceiling as the
        // fallback when available space says the machine is under disk pressure.
        let bytes = match size {
            disk::Size::Private => measured.bytes?,
            disk::Size::Logical => size.measure(&dirs)?,
        };
        if bytes <= ceiling {
            return Ok(());
        }
        let mut guard = if bytes <= hard_ceiling(ceiling) && has_headroom {
            match self.probe_cleanup_lock(tree, &row, "")? {
                CleanupLock::Acquired(guard) => guard,
                CleanupLock::Busy { .. } => return Ok(()),
            }
        } else {
            self.lock_for_cleanup(tree, &row, stopped)?
        };
        let dirs = self.directories(&self.lock(), &row);
        // Another build may have cleaned while this one waited for the lock.
        if size.measure(&dirs)? <= ceiling {
            return Ok(());
        }
        let _step = crate::steps::during(format!("cleaning {tree} under its build ceiling"));
        let mode = if has_headroom {
            disk::CleanupMode::Routine
        } else {
            disk::CleanupMode::DiskPressure
        };
        let mut passes = Vec::new();
        let mut released = 0_u64;
        let result = disk::clean(
            &dirs,
            ceiling,
            &measured.fingerprints,
            size,
            mode,
            || self.invalidate_outputs(tree, &mut guard),
            |stage, bytes| {
                passes.push(stage);
                released = released.saturating_add(bytes);
                self.report_cleanup(format!(
                    "cleaned {stage} in {tree} to enforce the build ceiling ({bytes} bytes)"
                ));
            },
        );
        let family = (!passes.is_empty()).then(|| passes.join(","));
        self.record_tree_event(&self.lock(), tree, "clean", family, Some(released), None);
        result?;
        Ok(())
    }

    /// Makes cached builds check their outputs again before any deletion can take effect.
    pub(super) fn invalidate_outputs(&self, tree: &TreeId, guard: &mut File) -> Result<()> {
        invalidate_artifacts(guard)?;
        self.inner.builds.forget(tree);
        let mut locked = self.lock();
        locked.build_space.measuring.remove(tree);
        if let Some(mut current) =
            store::get(&locked.db, tree.as_str()).map_err(|error| store_error(&error))?
        {
            current.built_commit = None;
            store::upsert(&locked.db, &current).map_err(|error| store_error(&error))?;
        }
        Ok(())
    }

    fn volume_has_headroom(&self, ceiling: u64) -> bool {
        let (root, _) = self.build_volume();
        volume_space(&root).is_none_or(|disk| disk.available >= ceiling)
    }

    pub(super) fn probe_cleanup_lock(
        &self,
        tree: &TreeId,
        row: &rows::Tree,
        lease_owner: &str,
    ) -> Result<CleanupLock> {
        let path = Path::new(&row.path);
        let legacy = Self::legacy_command(&self.lock(), path).cloned();
        let mut command = None;
        let blocker = if Seeding::involves(path) {
            "a build directory copy".to_owned()
        } else if let Some(run) = legacy {
            format!("supervised run {}", run.dir().display())
        } else {
            let guard = try_exclusive(path)?;
            if guard.is_none() {
                command = self.command_owner(path);
            }
            if let Some(command) = &command {
                command.description.clone()
            } else {
                let occupants = self.tree_occupants(tree, path)?;
                match (guard, occupants.as_slice()) {
                    (Some(guard), []) => return Ok(CleanupLock::Acquired(guard)),
                    (None, []) => "the shared tree command lock".to_owned(),
                    (_, processes) => processes
                        .iter()
                        .map(describe_occupant)
                        .collect::<Vec<_>>()
                        .join(", "),
                }
            }
        };
        Ok(CleanupLock::Busy {
            reason: format!("{blocker} before cleaning build outputs in {tree}{lease_owner}"),
            progress: command.map(|command| command.progress),
        })
    }

    /// Waits until an over-ceiling tree is safe to clean, naming the command in its way.
    fn lock_for_cleanup(
        &self,
        tree: &TreeId,
        row: &rows::Tree,
        stopped: &dyn Fn() -> bool,
    ) -> Result<File> {
        let mut waiting: Option<crate::steps::Waiting> = None;
        let lease_owner = row
            .owner
            .as_deref()
            .map_or_else(String::new, |owner| format!(", leased to {owner}"));
        loop {
            if stopped() {
                return Err(Error::Conflict(format!(
                    "stopped waiting to clean the build outputs in {tree}"
                )));
            }
            match self.probe_cleanup_lock(tree, row, &lease_owner)? {
                CleanupLock::Acquired(guard) => return Ok(guard),
                CleanupLock::Busy { reason, progress } => {
                    if let Some(waiting) = &waiting {
                        waiting.update(&reason, progress.as_ref(), None);
                    } else {
                        waiting = Some(crate::steps::waited::waiting_with_progress(
                            &reason, progress, None,
                        ));
                    }
                    thread::sleep(std::time::Duration::from_millis(250));
                }
            }
        }
    }

    pub(super) fn report_cleanup(&self, text: String) {
        eprintln!("ignite: {text}");
        self.lock().build_space.last_cleanup = Some((self.inner.clock.now(), text));
    }
}

pub(super) enum CleanupLock {
    Acquired(File),
    Busy {
        reason: String,
        progress: Option<std::sync::Arc<crate::build::BuildProgress>>,
    },
}

fn hard_ceiling(ceiling: u64) -> u64 {
    ceiling.saturating_add(ceiling / 2)
}
