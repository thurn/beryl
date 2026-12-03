//! Moves the hub's login service on this machine onto the release the daemon runs.
//!
//! The hub reports a version in its heartbeat replies, and every daemon follows it, so the hub
//! must report each new release. It used to be kickstarted for every release, and Ignite lands
//! dozens a day: each restart cut off the requests in flight and made daemons wait, although
//! most releases change nothing the hub runs. Now a release kickstarts the hub only when it
//! changes the hub's code ([`crate::update::scope::hub_changes`]). For any other release the
//! daemon writes the release's commit to the hub directory's `adopted-version`, and the hub's
//! next upkeep pass, within about a minute, records it as the hub's version
//! (`ignite_hub::upkeep::adopt_version`). When Git cannot compare the two versions, the hub is
//! kickstarted as before.

use std::sync::PoisonError;

use ignite_core::ids::Commit;

use super::{HUB_KICK_GAP_S, SelfUpdate};
use crate::update::ExecutableStore;
use crate::update::scope::{Source, hub_changes, summary};

impl SelfUpdate {
    /// Whether this is the hub's machine and the daemon runs `bin/current`, which the hub's
    /// service starts too: a hub on another version is then the one behind.
    pub(super) fn hub_lags_behind(&self, own: &Commit) -> bool {
        self.hub_service.installed() && self.store.current_commit().as_ref() == Some(own)
    }

    /// Moves the hub that reports `hub`, behind this daemon's `own` release, unless that was
    /// done for `own` less than [`HUB_KICK_GAP_S`] ago. The first time for a release, a hub
    /// whose code `own` does not change is asked to take it on. After that, or when the code
    /// changed or `hub` is a rejected release, whose executable the hub must leave, the hub is
    /// kickstarted.
    pub(super) fn catch_the_hub_up(&self, hub: &Commit, own: &Commit) {
        let now = self.clock.now();
        let mut kicked = self
            .hub_kicked
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let earlier = kicked.as_ref().filter(|(_, release)| release == own);
        if earlier.is_some_and(|(at, _)| now.seconds_since(*at) < HUB_KICK_GAP_S) {
            return;
        }
        let asked = earlier.is_none()
            && !self.store.is_rejected(hub)
            && self.hub_code_unchanged(hub, own)
            && self.ask_the_hub(own);
        *kicked = Some((now, own.clone()));
        if asked {
            return;
        }
        eprintln!("ignite: the hub runs {hub}, behind this daemon; restarting the hub");
        if let Err(error) = self.hub_service.kickstart() {
            eprintln!("ignite: cannot restart the hub: {error}");
        }
    }

    /// On the hub's machine, moves the hub onto the release of `executable` before the daemon
    /// restarts into it or takes it on, unless the hub already `reported` that version. A
    /// release that changes none of the hub's code is handed to the running hub to report. Any
    /// other release kickstarts the hub's service: `bin/current` already points at it, so the
    /// hub comes back on the new build and tells every other daemon. A hub that fails to restart
    /// does not hold the daemon back; the daemon tries again (see
    /// [`SelfUpdate::catch_the_hub_up`]).
    pub(super) fn restart_hub_first(
        &self,
        reported: Option<&Commit>,
        executable: &std::path::Path,
    ) {
        let Some(target) = ExecutableStore::version_of(executable) else {
            return;
        };
        if reported == Some(&target) || !self.hub_service.installed() {
            return;
        }
        // Recorded either way, so that the heartbeats that come before the hub reports the
        // release do not move it again at once.
        *self
            .hub_kicked
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((self.clock.now(), target.clone()));
        if reported.is_some_and(|reported| self.hub_code_unchanged(reported, &target))
            && self.ask_the_hub(&target)
        {
            return;
        }
        eprintln!("ignite: restarting the hub before the daemon");
        if let Err(error) = self.hub_service.kickstart() {
            eprintln!("ignite: cannot restart the hub: {error}");
        }
    }

    /// Whether a hub started from `from` runs the same code as one started from `to`, which
    /// follows it. False when Git cannot tell, so that the hub restarts.
    fn hub_code_unchanged(&self, from: &Commit, to: &Commit) -> bool {
        if !self.git.is_ancestor(from, to).unwrap_or(false) {
            return false;
        }
        match hub_changes(self.git.as_ref(), Source::ignite(&self.checks), from, to) {
            Ok(changes) if changes.is_empty() => true,
            Ok(changes) => {
                eprintln!(
                    "ignite: release {to} changes the hub's code: {}",
                    summary(&changes)
                );
                false
            }
            Err(error) => {
                eprintln!("ignite: cannot compare the hub's {from} with release {to}: {error}");
                false
            }
        }
    }

    /// Asks the running hub to report `target`. False when the request could not be written,
    /// so that the hub restarts instead.
    fn ask_the_hub(&self, target: &Commit) -> bool {
        match self.hub_service.adopt(target) {
            Ok(()) => {
                eprintln!(
                    "ignite: release {target} changes none of the hub's code; the hub takes it \
                     on without a restart"
                );
                true
            }
            Err(error) => {
                eprintln!("ignite: cannot ask the hub to take on {target}: {error}");
                false
            }
        }
    }
}
