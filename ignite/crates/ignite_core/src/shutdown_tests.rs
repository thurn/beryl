use super::*;
use crate::fleet::MachineSetting;

/// Pacific standard time, minutes east of UTC.
const PST: i32 = -480;

fn utc(text: &str) -> Timestamp {
    Timestamp::parse(text).unwrap()
}

/// Friday 2026-12-11, 10:00 PM Pacific.
fn friday_night() -> Timestamp {
    utc("2026-12-12T06:00:00Z")
}

#[test]
fn a_weekday_and_time_name_the_next_such_moment_in_local_time() {
    let now = friday_night();
    let monday = parse_moment("monday 7pm", now, PST).unwrap();
    assert_eq!(monday, utc("2026-12-15T03:00:00Z"));
    assert_eq!(local_text(monday, PST), "Mon Dec 14 7:00 PM");
    assert_eq!(parse_moment("Mon 19:00", now, PST).unwrap(), monday);
    assert_eq!(parse_moment("2026-12-14 19:00", now, PST).unwrap(), monday);
    // Friday's 9pm has passed, so "fri 9pm" is a week ahead and "11pm" is tonight.
    assert_eq!(
        parse_moment("fri 9pm", now, PST).unwrap(),
        utc("2026-12-19T05:00:00Z")
    );
    assert_eq!(
        parse_moment("11pm", now, PST).unwrap(),
        utc("2026-12-12T07:00:00Z")
    );
    assert_eq!(
        parse_moment("tomorrow 12am", now, PST).unwrap(),
        utc("2026-12-12T08:00:00Z")
    );
    assert!(parse_moment("today 9pm", now, PST).is_err());
    assert!(parse_moment("someday 7pm", now, PST).is_err());
    assert!(parse_moment("13pm", now, PST).is_err());
}

#[test]
fn durations_add_their_parts() {
    assert_eq!(parse_duration("5m"), Ok(300.0));
    assert_eq!(parse_duration("1h30m"), Ok(5400.0));
    assert_eq!(parse_duration("90s"), Ok(90.0));
    assert!(parse_duration("5").is_err());
    assert!(parse_duration("m").is_err());
    assert!(parse_duration("0m").is_err());
}

fn fleet_with(state: MachineState, shutdown: Shutdown) -> FleetSettings {
    let mut settings = FleetSettings::default();
    settings.machines.insert(
        "cygnus".to_owned(),
        MachineSetting {
            state,
            shutdown: Some(shutdown),
            ..MachineSetting::default()
        },
    );
    settings
}

/// A shutdown asked for on Friday for Monday 7 PM leaves the machine working until 6 PM,
/// then sets it off, and gives back the state it had once the shutdown ends.
#[test]
fn the_drain_starts_an_hour_ahead_and_the_end_restores_the_state() {
    let at = utc("2026-12-15T03:00:00Z");
    let mut settings = fleet_with(MachineState::ChecksOnly, Shutdown::new(at, friday_night()));
    assert!(
        settings
            .drain_shutdowns(at.plus_seconds(-3601.0))
            .is_empty()
    );
    assert_eq!(
        settings.drain_shutdowns(at.plus_seconds(-3600.0)),
        vec!["cygnus".to_owned()]
    );
    let drained = settings.machine("cygnus");
    assert_eq!(drained.state, MachineState::Off);
    assert_eq!(
        drained.shutdown.unwrap().resume,
        Some(MachineState::ChecksOnly)
    );
    // A second pass changes nothing, so upkeep writes no new version.
    assert!(settings.drain_shutdowns(at).is_empty());

    assert!(settings.end_shutdown("cygnus"));
    let ended = settings.machine("cygnus");
    assert_eq!(
        (ended.state, ended.shutdown),
        (MachineState::ChecksOnly, None)
    );
    assert!(!settings.end_shutdown("cygnus"));
}

/// `--in 5m` drains at once, and a boot from before the request is not the reboot.
#[test]
fn a_near_deadline_drains_at_once_and_waits_for_a_new_boot() {
    let now = friday_night();
    let shutdown = Shutdown::new(now.plus_seconds(300.0), now);
    let mut settings = fleet_with(MachineState::Active, shutdown);
    assert_eq!(settings.drain_shutdowns(now).len(), 1);
    assert_eq!(shutdown.wrap_up_from(), now);

    let booted_earlier = Some(now.plus_seconds(-1800.0));
    assert_eq!(
        shutdown.ended(booted_earlier, now.plus_seconds(600.0)),
        None
    );
    let rebooted = Some(now.plus_seconds(400.0));
    assert_eq!(
        shutdown.ended(rebooted, now.plus_seconds(600.0)),
        Some(Ended::Rebooted)
    );
    assert_eq!(
        shutdown.ended(booted_earlier, shutdown.at.plus_seconds(NO_REBOOT_S)),
        Some(Ended::NoReboot)
    );
}

#[test]
fn the_plan_reads_in_local_time() {
    let at = utc("2026-12-15T03:00:00Z");
    let text = Shutdown::new(at, friday_night()).describe(friday_night(), PST);
    assert_eq!(
        text,
        "shuts down at Mon Dec 14 7:00 PM; takes no new work from Mon Dec 14 6:00 PM, tells its \
         sessions to wrap up at Mon Dec 14 6:45 PM, and stops the sessions still holding tickets \
         at the deadline"
    );
}
