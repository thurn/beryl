//! Build slots for the tickets that may land during an emergency: the emergency's own ticket and
//! those it allows to land (`ignite emergency allow`), such as a justiciar's fix for a failing
//! tip check, the regression ticket or a recovery ticket.
//!
//! On 2026-12-09, during a landings freeze, the justiciar's one-line fix for the failing tip check
//! waited more than 40 minutes for a build slot, and its `ignite test` before that waited 50
//! minutes and never built. The whole fleet's landings were frozen meanwhile. A ticket's landing
//! gate runs in the ticket's own tree, so it competed for the ordinary slots with every other
//! ticket, and four of the machine's six slots were held by leased trees whose tickets the freeze
//! refused to land. A build only clears free trees and leases nobody holds, so those four kept
//! their slots, and the justiciar freed them by hand with `ignite trees evict`.
//!
//! Now a build in the tree of a ticket the emergency lets land may take any free slot, including
//! the one kept for tip verification and landing trees (`ordinary_limit`). When none is free and
//! no free tree can be cleared, it deletes at once the build output of the least recently used
//! leased tree whose landing the freeze refused (`landing_refused_by_freeze`), as `ignite trees
//! evict` does, and the ticket that leases that tree is told. A tree with a command running in
//! it is passed over, so no running command loses its output. With no such tree, it asks each
//! idle prebuild to stop, which frees the prebuild's tree for the next try. Each such deletion
//! is recorded as a `clean` tree event, as a clear for a build slot is.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ignite_core::ids::{TicketId, TreeId};
use ignite_core::protocol::tickets::{BatchRequest, Operation};
use ignite_core::traits::{Hub, Result};
use ignite_store::local::{rows, trees as store};

use super::super::{Kind, Locked, Seeding, Trees, disk, store_error};
use super::{invalidate_artifacts, try_exclusive};

/// The `family` of the `clean` tree event that records an eviction for a ticket the emergency
/// lets land.
const FROZEN_FAMILY: &str = "build directories for an emergency landing";

/// Tells the ticket that leases an evicted tree why its build output is gone.
pub(crate) type FreezeNotice = Arc<dyn Fn(&TicketId, String) + Send + Sync>;

/// A [`FreezeNotice`] that comments on the ticket at `hub`, on a thread of its own so the build
/// that took the slot does not wait for the hub.
pub(crate) fn hub_freeze_notice(hub: Arc<dyn Hub>) -> FreezeNotice {
    Arc::new(move |ticket: &TicketId, text: String| {
        let (hub, ticket) = (hub.clone(), ticket.clone());
        let posted = std::thread::Builder::new()
            .name("ignite-freeze-notice".to_owned())
            .spawn(move || {
                let request = BatchRequest {
                    preconditions: Vec::new(),
                    ops: vec![Operation::Comment {
                        id: ticket.to_string(),
                        text,
                    }],
                };
                if let Err(error) = hub.batch(&request) {
                    eprintln!(
                        "ignite: {ticket} was not told its build output was evicted: {error}"
                    );
                }
            });
        if let Err(error) = posted {
            eprintln!("ignite: cannot start telling a ticket of an eviction: {error}");
        }
    })
}

/// The loop name of an idle prebuild, the build of a free tree ahead of need.
const IDLE_PREBUILD: &str = "ignite-idle-prebuild";

/// A leased tree whose build output a build of an allowed ticket deletes.
pub(super) struct FrozenEviction {
    row: rows::Tree,
    guard: File,
    id: TreeId,
    directories: Vec<PathBuf>,
    /// The ticket whose build takes the slot.
    for_ticket: String,
}

impl Trees {
    /// Says how to tell a ticket that a build of an allowed ticket deleted its tree's build
    /// output during an emergency. Without one, the eviction is only logged.
    pub(crate) fn on_freeze_eviction(&self, notice: FreezeNotice) {
        self.lock().build_space.freeze_notice = Some(notice);
    }

    /// Whether `row` is the tree of a ticket the emergency in force lets land.
    pub(super) fn may_land_in_emergency(&self, locked: &Locked, row: &rows::Tree) -> bool {
        row.kind == Kind::Ticket.as_str()
            && row
                .ticket
                .as_deref()
                .and_then(|ticket| TicketId::new(ticket).ok())
                .is_some_and(|ticket| {
                    crate::emergency::in_force_in(&locked.db, self.inner.clock.now())
                        .is_some_and(|emergency| emergency.allows(&ticket, "land"))
                })
    }

    /// The least recently used tree among the occupied `rows` that is leased to a ticket whose
    /// landing the freeze refused, with no build, seed or command in it, locked for deleting
    /// its output; `for_ticket`'s build takes its slot. With none, asks each idle prebuild to
    /// stop and returns `None`.
    pub(super) fn frozen_eviction(
        &self,
        locked: &mut Locked,
        rows: &[rows::Tree],
        for_ticket: &str,
    ) -> Result<Option<FrozenEviction>> {
        let mut frozen: Vec<&rows::Tree> = rows
            .iter()
            .filter(|row| {
                row.landing_refused_by_freeze
                    && row.state == store::State::Leased.as_str()
                    && disk::id_of(row).is_ok_and(|id| !Self::has_build_slot(locked, &id))
                    && !Seeding::involves(Path::new(&row.path))
                    && !Self::legacy_command_in(locked, Path::new(&row.path))
            })
            .collect();
        frozen.sort_by(|a, b| a.last_used.cmp(&b.last_used).then_with(|| a.id.cmp(&b.id)));
        for row in frozen {
            let id = disk::id_of(row)?;
            let path = Path::new(&row.path);
            if self.inner.steps.in_tree(&id, path).is_empty()
                && let Some(guard) = try_exclusive(path)?
                && self.tree_processes_clear(&id, path)?
            {
                locked.build_space.reclaiming = true;
                locked.build_space.measuring.remove(&id);
                return Ok(Some(FrozenEviction {
                    directories: self.directories(locked, row),
                    row: row.clone(),
                    guard,
                    id,
                    for_ticket: for_ticket.to_owned(),
                }));
            }
        }
        for row in rows
            .iter()
            .filter(|row| row.state == store::State::Prebuilding.as_str())
        {
            let id = disk::id_of(row)?;
            for activity in self.inner.steps.in_tree(&id, Path::new(&row.path)) {
                if matches!(activity.kind(), crate::steps::Kind::Loop(name) if name == IDLE_PREBUILD)
                {
                    let _ = activity.request_stop();
                }
            }
        }
        Ok(None)
    }

    /// Deletes the evicted tree's build output under its command lock, keeping its lease, and
    /// tells the ticket that leases it.
    pub(super) fn evict_frozen(&self, eviction: FrozenEviction) -> Result<()> {
        let FrozenEviction {
            row,
            mut guard,
            id,
            directories,
            for_ticket,
        } = eviction;
        // Cached successes go first, in case the deletion stops partway.
        self.inner.builds.forget(&id);
        let cleared = invalidate_artifacts(&mut guard)
            .map_err(Into::into)
            .and_then(|()| self.forget_built_commit(&row))
            .and_then(|()| {
                directories
                    .iter()
                    .try_for_each(|dir| disk::remove_output(dir).map_err(Into::into))
            });
        drop(guard);
        let notice = {
            let mut locked = self.lock();
            locked.build_space.reclaiming = false;
            locked.build_space.freeze_notice.clone()
        };
        cleared?;
        self.record_tree_event(
            &self.lock(),
            &id,
            "clean",
            Some(FROZEN_FAMILY.to_owned()),
            None,
            None,
        );
        self.report_cleanup(format!(
            "evicted {id}'s build directories, whose ticket the emergency refuses to land, for a \
             build of {for_ticket}"
        ));
        if let (Some(notice), Some(ticket)) = (
            notice,
            row.ticket.as_deref().and_then(|t| TicketId::new(t).ok()),
        ) {
            notice(
                &ticket,
                format!(
                    "The daemon deleted the build output of tree {id}, which this ticket leases, \
                     to free a build slot for {for_ticket}, which may land during the emergency \
                     in force. This ticket may not land until the emergency ends. The lease is \
                     kept; the next build in the tree starts from nothing."
                ),
            );
        }
        Ok(())
    }

    fn forget_built_commit(&self, row: &rows::Tree) -> Result<()> {
        let locked = self.lock();
        if let Some(mut current) =
            store::get(&locked.db, &row.id).map_err(|error| store_error(&error))?
        {
            current.built_commit = None;
            store::upsert(&locked.db, &current).map_err(|error| store_error(&error))?;
        }
        Ok(())
    }
}
