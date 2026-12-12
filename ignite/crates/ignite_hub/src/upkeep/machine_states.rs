//! Returning a machine to `active` when its `checks-only` or `off` state ends.
//!
//! The same module carries out a planned shutdown's steps that the hub owns: the drain that
//! sets the machine `off` ahead of its deadline, and the end that gives its state back once it
//! has rebooted ([`ignite_core::shutdown`]).
//!
//! A session that sets a machine's state gets an end time by default
//! ([`ignite_core::fleet::SESSION_STATE_HOURS`]), so a mitigation cannot outlive the incident
//! that called for it. If the reason still holds when the state ends, the escalations that
//! found it the first time (a silent machine) fire again. A slow platform wait files no
//! ticket, so nothing of it fires again; the master-lag alert and the landings freeze watch
//! the tip instead.

use rusqlite::Connection;

use ignite_core::fleet::MachineState;
use ignite_core::shutdown::Ended;
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::fleet_settings::{self, PutOutcome};

/// The actor recorded in the fleet change log for a state that ended.
pub const ACTOR: &str = "ignite upkeep: state ended";

/// The actor recorded when a planned shutdown's drain sets a machine `off`.
pub const DRAIN_ACTOR: &str = "ignite upkeep: shutdown drain";

/// Sets `off` each machine whose planned shutdown is within its drain (see
/// [`ignite_core::shutdown`]), and returns their names. A write that races another edit is left
/// to the next pass.
pub fn drain(conn: &mut Connection, now: Timestamp) -> Result<Vec<String>> {
    let before = fleet_settings::settings(conn)?;
    let mut proposed = before.clone();
    let drained = proposed.drain_shutdowns(now);
    if drained.is_empty() {
        return Ok(drained);
    }
    match fleet_settings::put(conn, before.version, proposed, DRAIN_ACTOR, now)? {
        PutOutcome::Stored(_) => Ok(drained),
        PutOutcome::Conflict(_) => Ok(Vec::new()),
    }
}

/// Ends the planned shutdown of the machine named `name` when a heartbeat at `now` from a
/// machine that booted at `booted_at` shows it rebooted, or that the deadline is long past
/// without a reboot. The machine gets back the state it had before the drain. Returns why it
/// ended, if it did.
pub fn returned(
    conn: &mut Connection,
    name: &str,
    booted_at: Option<Timestamp>,
    now: Timestamp,
) -> Result<Option<Ended>> {
    let before = fleet_settings::settings(conn)?;
    let Some(ended) = before
        .machine(name)
        .shutdown
        .and_then(|shutdown| shutdown.ended(booted_at, now))
    else {
        return Ok(None);
    };
    let mut proposed = before.clone();
    proposed.end_shutdown(name);
    let actor = match ended {
        Ended::Rebooted => "ignite: the machine rebooted",
        Ended::NoReboot => "ignite: the machine did not reboot within 2 hours of its shutdown",
    };
    match fleet_settings::put(conn, before.version, proposed, actor, now)? {
        PutOutcome::Stored(_) => Ok(Some(ended)),
        PutOutcome::Conflict(_) => Ok(None),
    }
}

/// Sets each machine whose state has ended back to `active`, and returns their names. A write
/// that races another edit is left to the next pass.
pub fn lapse(conn: &mut Connection, now: Timestamp) -> Result<Vec<String>> {
    let before = fleet_settings::settings(conn)?;
    let lapsed = before.lapsed_states(now);
    if lapsed.is_empty() {
        return Ok(lapsed);
    }
    let mut proposed = before.clone();
    for name in &lapsed {
        if let Some(setting) = proposed.machines.get_mut(name) {
            setting.state = MachineState::Active;
            setting.state_until = None;
        }
    }
    match fleet_settings::put(conn, before.version, proposed, ACTOR, now)? {
        PutOutcome::Stored(_) => Ok(lapsed),
        PutOutcome::Conflict(_) => Ok(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use ignite_core::fleet::{FleetSettings, MachineSetting};
    use ignite_store::hub::open_in_memory;

    use super::*;

    fn set(conn: &mut Connection, state: MachineState, until: Option<Timestamp>, now: Timestamp) {
        let before = fleet_settings::settings(conn).unwrap();
        let mut proposed = before.clone();
        proposed.machines.insert(
            "cygnus".to_owned(),
            MachineSetting {
                state,
                state_until: until,
                ..MachineSetting::default()
            },
        );
        fleet_settings::put(conn, before.version, proposed, "cli-claude-1", now).unwrap();
    }

    fn state(conn: &Connection) -> MachineSetting {
        fleet_settings::settings(conn).unwrap().machine("cygnus")
    }

    /// The 2026-11-26 incident: a justiciar set cygnus to checks-only at 12:42. With a
    /// four-hour end, upkeep returns it to active at 16:42 and records who did.
    #[test]
    fn a_session_state_returns_to_active_when_it_ends() {
        let mut conn = open_in_memory().unwrap();
        let set_at = Timestamp::parse("2026-11-26T12:42:50Z").unwrap();
        let ends = set_at.plus_seconds(4.0 * 3600.0);
        set(&mut conn, MachineState::ChecksOnly, Some(ends), set_at);

        assert!(
            lapse(&mut conn, ends.plus_seconds(-60.0))
                .unwrap()
                .is_empty()
        );
        assert_eq!(state(&conn).state, MachineState::ChecksOnly);

        assert_eq!(lapse(&mut conn, ends).unwrap(), vec!["cygnus".to_owned()]);
        assert_eq!(state(&conn), MachineSetting::default());
        assert_eq!(
            fleet_settings::state_actor(&conn, "cygnus")
                .unwrap()
                .as_deref(),
            Some(ACTOR)
        );
        assert!(
            lapse(&mut conn, ends.plus_seconds(60.0))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_state_without_an_end_stays() {
        let mut conn = open_in_memory().unwrap();
        let now = Timestamp::parse("2026-11-26T12:00:00Z").unwrap();
        set(&mut conn, MachineState::Off, None, now);
        assert!(lapse(&mut conn, now.plus_seconds(1e6)).unwrap().is_empty());
        assert_eq!(state(&conn).state, MachineState::Off);
    }

    /// A later change of state without an end time (from the dashboard, say) does not
    /// inherit the earlier end, and `active` never keeps one.
    #[test]
    fn a_new_state_drops_the_old_end() {
        let mut conn = open_in_memory().unwrap();
        let now = Timestamp::parse("2026-11-26T12:00:00Z").unwrap();
        let ends = now.plus_seconds(3600.0);
        set(&mut conn, MachineState::ChecksOnly, Some(ends), now);
        let before = fleet_settings::settings(&conn).unwrap();
        let mut proposed: FleetSettings = before.clone();
        proposed.machines.get_mut("cygnus").unwrap().state = MachineState::Off;
        fleet_settings::put(&mut conn, before.version, proposed, "operator", now).unwrap();
        assert_eq!(state(&conn).state_until, None);
        assert!(lapse(&mut conn, ends).unwrap().is_empty());

        set(&mut conn, MachineState::Active, Some(ends), now);
        assert_eq!(state(&conn).state_until, None);
    }

    fn plan_shutdown(conn: &mut Connection, at: Timestamp, now: Timestamp) {
        let before = fleet_settings::settings(conn).unwrap();
        let mut proposed = before.clone();
        proposed
            .machines
            .entry("cygnus".to_owned())
            .or_default()
            .shutdown = Some(ignite_core::shutdown::Shutdown::new(at, now));
        fleet_settings::put(conn, before.version, proposed, "ignite", now).unwrap();
    }

    /// A shutdown planned on Friday for Monday at 7 PM Pacific: upkeep sets cygnus off at 6 PM,
    /// and the first heartbeat after the reboot sets it back to checks-only.
    #[test]
    fn a_planned_shutdown_drains_the_machine_and_its_reboot_restores_it() {
        let mut conn = open_in_memory().unwrap();
        let friday = Timestamp::parse("2026-12-12T06:00:00Z").unwrap();
        let at = Timestamp::parse("2026-12-15T03:00:00Z").unwrap();
        set(&mut conn, MachineState::ChecksOnly, None, friday);
        plan_shutdown(&mut conn, at, friday);

        assert!(
            drain(&mut conn, at.plus_seconds(-3700.0))
                .unwrap()
                .is_empty()
        );
        assert_eq!(state(&conn).state, MachineState::ChecksOnly);
        let drained_at = at.plus_seconds(-3600.0);
        assert_eq!(
            drain(&mut conn, drained_at).unwrap(),
            vec!["cygnus".to_owned()]
        );
        assert_eq!(state(&conn).state, MachineState::Off);
        assert_eq!(
            fleet_settings::state_actor(&conn, "cygnus")
                .unwrap()
                .as_deref(),
            Some(DRAIN_ACTOR)
        );

        // A heartbeat from before the reboot changes nothing.
        let booted_long_ago = Some(friday.plus_seconds(-86_400.0));
        assert_eq!(
            returned(&mut conn, "cygnus", booted_long_ago, at).unwrap(),
            None
        );
        assert_eq!(state(&conn).state, MachineState::Off);

        let back = at.plus_seconds(6.0 * 3600.0);
        let booted = Some(at.plus_seconds(5.0 * 3600.0));
        assert_eq!(
            returned(&mut conn, "cygnus", booted, back).unwrap(),
            Some(Ended::Rebooted)
        );
        let restored = state(&conn);
        assert_eq!(
            (restored.state, restored.shutdown),
            (MachineState::ChecksOnly, None)
        );
    }
}
