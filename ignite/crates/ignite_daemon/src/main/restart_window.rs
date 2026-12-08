//! When a ready release restarts the daemon.
//!
//! On 2026-11-18 the daemon on the hub's machine restarted 16 times in under two hours, once for
//! each landed release that changed Ignite's code, and each restart reran every `ignite start`
//! in progress. A restart now waits for a quiet window: it goes ahead once no newer release has
//! appeared for `quiet_seconds` and nothing else holds it (a landing, when the release changes
//! the landing code, or a newer release still building), but never later than `cap_seconds` after the first release it waited with, so a
//! fix reaches the machine even while releases keep landing. A running landing that the restart
//! would stop holds it longer, up to `landing_cap_seconds`. On 2026-12-01 a daemon on a slow
//! machine restarted 11 times for releases, each 30 s after the release was ready, and every
//! restart into a release that changed the landing code stopped the landings running there and
//! ran them again from the start: one landing reported 12850 s spent in runs cut off this way,
//! and another gated for six hours across two restarts. All three numbers come from the
//! `[self_update]` section of `ignite.toml`. Once this policy would restart, a release that
//! changes tip code can give the active round up to five more minutes to finish its checks.
//! A push in progress holds the restart regardless
//! of the cap; [`super::selfupdate::SelfUpdate::after_heartbeat`] checks that before asking
//! here.

use ignite_core::config::SelfUpdateConfig;
use ignite_core::ids::{Commit, Handle};
use ignite_core::time::Timestamp;

const TIP_ROUND_HOLD_SECONDS: f64 = 300.0;

/// The releases a restart that is due waits with.
#[derive(Clone, Debug, PartialEq)]
struct Pending {
    /// When the first of them appeared: the cap counts from here.
    first: Timestamp,
    /// The newest of them, and when it appeared: the quiet window counts from here.
    newest: Commit,
    newest_at: Timestamp,
    /// When a restart into one of them was first asked for, which happens once a release is
    /// built and ready: the time before this went to building, not to the hold.
    ready_at: Option<Timestamp>,
    /// Whether a running landing held the restart when it was last asked about, which makes
    /// its cap `landing_cap_seconds`.
    landing: bool,
    /// The round that was active when the restart first waited for tip verification, and its
    /// deadline. New releases and new rounds do not extend it.
    tip_round: Option<(Handle, Timestamp)>,
}

/// What holds a restart that is due, as [`RestartWindow::decide`] is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held<'a> {
    /// A landing runs that the restart would stop and run again: held up to
    /// `landing_cap_seconds`.
    Landing,
    /// Something else, named for the log, such as a newer release that builds: held up to
    /// `cap_seconds`.
    Other(&'a str),
}

/// What [`RestartWindow::decide`] found.
#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    /// Restart now. `waited` counts the seconds since the first pending release appeared, which
    /// takes in its build; `held` counts those since a release was first ready, which the
    /// window held it.
    Go { waited: f64, held: f64 },
    /// Wait. The reason is logged once, when the wait begins.
    Wait,
}

/// Collects the releases that appear while a restart is pending and says when it may go ahead.
#[derive(Debug)]
pub struct RestartWindow {
    config: SelfUpdateConfig,
    pending: Option<Pending>,
    /// Whether the wait has been logged since the first pending release.
    said: bool,
}

impl RestartWindow {
    pub fn new(config: SelfUpdateConfig) -> Self {
        Self {
            config,
            pending: None,
            said: false,
        }
    }

    /// Records that the release `commit` appeared at `now`. A release already recorded as the
    /// newest leaves the quiet window where it is.
    pub fn saw(&mut self, commit: &Commit, now: Timestamp) {
        match &mut self.pending {
            Some(pending) if pending.newest == *commit => {}
            Some(pending) => {
                pending.newest = commit.clone();
                pending.newest_at = now;
            }
            None => {
                self.pending = Some(Pending {
                    first: now,
                    newest: commit.clone(),
                    newest_at: now,
                    ready_at: None,
                    landing: false,
                    tip_round: None,
                });
            }
        }
    }

    /// The newest release seen since the last restart or release taken on, if any.
    pub fn newest(&self) -> Option<&Commit> {
        self.pending.as_ref().map(|pending| &pending.newest)
    }

    /// Forgets the pending releases, after a restart failed or a release was taken on without
    /// one.
    pub fn clear(&mut self) {
        self.pending = None;
        self.said = false;
    }

    /// Whether a restart into `target` may go ahead at `now`. `held` says what else holds it
    /// (a landing runs, a newer release builds), if anything. A restart with no recorded
    /// release, such as one into the hub's version, starts its window now. It is asked only
    /// once a release is ready, so a release that took longer than the cap to build restarts at
    /// the first call.
    pub fn decide(&mut self, target: &Commit, now: Timestamp, held: Option<Held>) -> Decision {
        let config = self.config;
        if self.pending.is_none() {
            self.saw(target, now);
        }
        let Some(pending) = &mut self.pending else {
            return Decision::Go {
                waited: 0.0,
                held: 0.0,
            };
        };
        pending.landing = held == Some(Held::Landing);
        let cap = pending.cap(&config);
        let waited = now.seconds_since(pending.first);
        let held_for = now.seconds_since(*pending.ready_at.get_or_insert(now));
        if waited >= cap {
            return Decision::Go {
                waited,
                held: held_for,
            };
        }
        let quiet_for = now.seconds_since(pending.newest_at);
        let why = match held {
            Some(Held::Landing) => "a landing runs".to_owned(),
            Some(Held::Other(why)) => why.to_owned(),
            None if quiet_for < config.quiet_seconds => format!(
                "no newer release has appeared for {:.0} s yet",
                config.quiet_seconds
            ),
            None => {
                return Decision::Go {
                    waited,
                    held: held_for,
                };
            }
        };
        if !self.said {
            eprintln!(
                "ignite: a new release is ready; the restart waits, at most {cap:.0} s from the \
                 first release, because {why}"
            );
            self.said = true;
        }
        Decision::Wait
    }

    /// Waits for the same eligible round until it finishes or its deadline arrives. Call only
    /// when the ordinary window would let the restart go ahead.
    pub fn hold_tip_round(&mut self, now: Timestamp, active: Handle) -> bool {
        let Some(pending) = &mut self.pending else {
            return false;
        };
        if let Some((round, deadline)) = &pending.tip_round {
            return *round == active && now < *deadline;
        }
        eprintln!(
            "ignite: a new release is ready; the restart waits up to {TIP_ROUND_HOLD_SECONDS:.0} s \
             for tip round {active} to finish checking the selected candidate"
        );
        pending.tip_round = Some((active, now.plus_seconds(TIP_ROUND_HOLD_SECONDS)));
        true
    }

    pub fn tip_round_deadline(&self) -> Option<Timestamp> {
        let (_, deadline) = self.pending.as_ref()?.tip_round.as_ref()?;
        Some(*deadline)
    }

    /// When the pending restart goes ahead if no newer release appears and nothing holds it:
    /// the end of the quiet window, or the cap if that comes first. `None` with nothing
    /// pending.
    pub fn due_at(&self) -> Option<Timestamp> {
        let pending = self.pending.as_ref()?;
        let quiet = pending.newest_at.plus_seconds(self.config.quiet_seconds);
        let cap = pending.first.plus_seconds(pending.cap(&self.config));
        Some(quiet.min(cap))
    }

    /// The latest moment the pending restart can be held to, a push aside: the landing cap
    /// while a landing holds it, extended to the tip round's deadline if needed. `None`
    /// with nothing pending.
    pub fn cap_at(&self) -> Option<Timestamp> {
        let pending = self.pending.as_ref()?;
        let cap = pending.first.plus_seconds(pending.cap(&self.config));
        Some(
            self.tip_round_deadline()
                .map_or(cap, |deadline| cap.max(deadline)),
        )
    }
}

impl Pending {
    /// The seconds from the first release that the restart may be held: `landing_cap_seconds`
    /// while a landing holds it, never less than `cap_seconds`.
    fn cap(&self, config: &SelfUpdateConfig) -> f64 {
        if self.landing {
            config.landing_cap_seconds.max(config.cap_seconds)
        } else {
            config.cap_seconds
        }
    }
}
