use ignite_os::service::HubServiceStatus;

use super::super::{HubAction, KICKSTART_GAP_S, MonitorState, decide_hub, run_once};
use super::{FakeMachine, at, home};

#[test]
fn a_hub_stuck_in_config_failure_after_kickstart_is_reregistered_once_per_outage() {
    let home = home();
    let stuck = HubServiceStatus {
        registered: true,
        has_pid: false,
        config_failed: true,
    };
    let silent = FakeMachine::new(true, true)
        .with_hub(false)
        .with_hub_status(stuck);
    assert!(run_once(&home, &silent, at(0.0)).is_empty());
    assert_eq!(
        run_once(&home, &silent, at(120.0)),
        ["the hub did not answer; kickstarted it"]
    );
    assert!(run_once(&home, &silent, at(240.0)).is_empty());
    assert_eq!(
        run_once(&home, &silent, at(120.0 + KICKSTART_GAP_S)),
        ["the hub launch agent was stuck in a configuration failure; re-registered it"]
    );
    // Still down after the cooldown: does not re-register a second time in the same outage.
    assert_eq!(
        run_once(&home, &silent, at(120.0 + 2.0 * KICKSTART_GAP_S)),
        ["the hub did not answer; kickstarted it"]
    );
    assert_eq!(
        silent.log(),
        ["kickstart hub", "reregister hub", "kickstart hub"]
    );
    // Answering clears the outage, so a later outage may re-register once again.
    let healthy = FakeMachine::new(true, true).with_hub(true);
    assert!(run_once(&home, &healthy, at(1000.0)).is_empty());
    assert!(run_once(&home, &silent, at(1400.0)).is_empty());
    assert_eq!(
        run_once(&home, &silent, at(1520.0)),
        ["the hub did not answer; kickstarted it"]
    );
    assert_eq!(
        run_once(&home, &silent, at(1520.0 + KICKSTART_GAP_S)),
        ["the hub launch agent was stuck in a configuration failure; re-registered it"]
    );
}

#[test]
fn a_healthy_or_transiently_restarting_hub_is_never_reregistered() {
    let stuck = HubServiceStatus {
        registered: true,
        has_pid: false,
        config_failed: true,
    };
    let mut state = MonitorState::default();
    assert_eq!(decide_hub(&mut state, true, true, stuck, at(0.0)), None);
    // One missed probe while restarting, then healthy.
    assert_eq!(decide_hub(&mut state, true, false, stuck, at(120.0)), None);
    assert_eq!(decide_hub(&mut state, true, true, stuck, at(240.0)), None);
    // Kickstarted once, then answers on the next run.
    assert_eq!(decide_hub(&mut state, true, false, stuck, at(360.0)), None);
    assert_eq!(
        decide_hub(&mut state, true, false, stuck, at(480.0)),
        Some(HubAction::Kickstart)
    );
    assert_eq!(decide_hub(&mut state, true, true, stuck, at(600.0)), None);
    // A service with a PID, no config failure, or not registered is kickstarted, not re-registered.
    for status in [
        HubServiceStatus {
            registered: true,
            has_pid: true,
            config_failed: true,
        },
        HubServiceStatus {
            registered: true,
            has_pid: false,
            config_failed: false,
        },
        HubServiceStatus {
            registered: false,
            has_pid: false,
            config_failed: true,
        },
    ] {
        let mut s = MonitorState::default();
        assert_eq!(decide_hub(&mut s, true, false, status, at(0.0)), None);
        assert_eq!(
            decide_hub(&mut s, true, false, status, at(120.0)),
            Some(HubAction::Kickstart)
        );
        assert_eq!(
            decide_hub(&mut s, true, false, status, at(120.0 + KICKSTART_GAP_S)),
            Some(HubAction::Kickstart)
        );
    }
}

#[test]
fn a_failed_hub_reregistration_reports_the_diagnostic_and_stays_bounded() {
    let home = home();
    let stuck = HubServiceStatus {
        registered: true,
        has_pid: false,
        config_failed: true,
    };
    let broken = FakeMachine::new(true, true)
        .with_hub(false)
        .with_hub_status(stuck)
        .with_hub_reregister_error("plist failed validation");
    assert!(run_once(&home, &broken, at(0.0)).is_empty());
    assert_eq!(
        run_once(&home, &broken, at(120.0)),
        ["the hub did not answer; kickstarted it"]
    );
    assert_eq!(
        run_once(&home, &broken, at(120.0 + KICKSTART_GAP_S)),
        [
            "the hub launch agent is stuck in a configuration failure; cannot re-register it: plist failed validation"
        ]
    );
    assert_eq!(
        run_once(&home, &broken, at(120.0 + 2.0 * KICKSTART_GAP_S)),
        ["the hub did not answer; kickstarted it"]
    );
}
