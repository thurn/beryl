//! The release publication queue of [`FakeHub`] (see `crate::protocol::hub::release_queue`): a
//! cloud landing whose release verdict passed queues its commit, as the real hub does, and a
//! settled commit leaves the queue. A fleet machine's landing queues nothing.

use std::sync::Mutex;

use crate::protocol::hub::Landed;
use crate::protocol::hub::release_queue::{
    PendingRelease, PendingReleases, PendingReleasesAsk, ReleaseSettled,
};
use crate::traits::Result;

use super::{FakeHub, lock};

/// What [`FakeHub`] keeps of the release queue.
#[derive(Debug, Default)]
pub(super) struct FakeReleases {
    pending: Mutex<Vec<PendingRelease>>,
    settled: Mutex<Vec<ReleaseSettled>>,
}

impl FakeHub {
    /// The commits waiting for the release ref, oldest first.
    pub fn queued_releases(&self) -> Vec<PendingRelease> {
        lock(&self.releases.pending).clone()
    }

    /// Every settlement reported so far, in order, repeats included.
    pub fn settled_releases(&self) -> Vec<ReleaseSettled> {
        lock(&self.releases.settled).clone()
    }

    /// Queues a cloud landing's release commit when it names one, which must be the landed
    /// commit.
    pub(super) fn queue_release(&self, landed: &Landed) {
        let Some(commit) = &landed.release else {
            return;
        };
        if !landed
            .machine
            .as_str()
            .starts_with(crate::config::CLOUD_MACHINE_PREFIX)
        {
            return;
        }
        if landed.work.commits.last() != Some(commit) {
            return;
        }
        let mut pending = lock(&self.releases.pending);
        if !pending.iter().any(|queued| queued.commit == *commit) {
            pending.push(PendingRelease {
                ticket: landed.ticket.clone(),
                commit: commit.clone(),
            });
        }
    }

    pub(super) fn fake_pending_releases(
        &self,
        _ask: &PendingReleasesAsk,
    ) -> Result<PendingReleases> {
        self.reachable()?;
        Ok(PendingReleases {
            pending: self.queued_releases(),
        })
    }

    pub(super) fn fake_release_settled(&self, settled: &ReleaseSettled) -> Result<()> {
        self.reachable()?;
        lock(&self.releases.pending)
            .retain(|queued| queued.ticket != settled.ticket || queued.commit != settled.commit);
        lock(&self.releases.settled).push(settled.clone());
        Ok(())
    }
}
