//! Warns when the Mac that serves the hub can go to sleep, which stops the whole fleet.
//!
//! On 2026-12-04 the hub's laptop ran on battery with its lid closed and went into clamshell
//! sleep, and no daemon could claim, land or verify anything for about 90 minutes. The hub holds
//! a system-sleep assertion while it serves (`hold_awake` in `main/loops.rs`), which keeps a Mac
//! on its charger awake, but nothing can keep one awake on battery with the lid closed.

use super::Finding;

/// What `pmset` says about where the machine's power comes from and when it sleeps.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Power {
    /// Whether `pmset -g batt` says the machine draws from the battery.
    pub on_battery: bool,
    /// Minutes of idleness before the system sleeps on the charger; 0 means never. `None` when
    /// `pmset -g custom` has no such line.
    pub ac_sleep_minutes: Option<u32>,
}

/// Reads the output of `pmset -g batt` and `pmset -g custom`.
pub(super) fn parse(batt: &str, custom: &str) -> Power {
    // The first line is `Now drawing from 'Battery Power'` or `Now drawing from 'AC Power'`.
    let on_battery = batt
        .lines()
        .next()
        .is_some_and(|line| line.contains("Battery Power"));
    // The profiles are headed `Battery Power:` and `AC Power:`, and their settings are indented.
    let mut in_ac = false;
    let mut ac_sleep_minutes = None;
    for line in custom.lines() {
        if !line.starts_with(char::is_whitespace) {
            in_ac = line.trim() == "AC Power:";
        } else if in_ac {
            let mut words = line.split_whitespace();
            if words.next() == Some("sleep") {
                ac_sleep_minutes = words.next().and_then(|n| n.parse().ok());
            }
        }
    }
    Power {
        on_battery,
        ac_sleep_minutes,
    }
}

pub(super) fn finding(power: &Power) -> Finding {
    let mut problems = Vec::new();
    if power.on_battery {
        problems.push("it runs on battery".to_owned());
    }
    if let Some(minutes) = power.ac_sleep_minutes.filter(|m| *m != 0) {
        problems.push(format!(
            "its charger profile sleeps the system after {minutes} min"
        ));
    }
    if problems.is_empty() {
        return Finding::ok(
            "power",
            "this hub machine is on its charger and does not sleep.",
        );
    }
    Finding::warning(
        "power",
        format!(
            "this machine serves the hub and can sleep, which stops the whole fleet: {}.",
            problems.join(" and ")
        ),
        "keep this Mac on its charger and run `sudo pmset -c sleep 0`",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BATT_ON_BATTERY: &str = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1) 80%; discharging; 5:00 remaining present: true\n";
    const BATT_ON_AC: &str = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1) 100%; charged; 0:00 remaining present: true\n";
    fn custom(ac_sleep: u32) -> String {
        format!(
            "Battery Power:\n lidwake 1\n sleep 1\n displaysleep 2\nAC Power:\n lidwake 1\n sleep {ac_sleep}\n displaysleep 10\n"
        )
    }

    #[test]
    fn on_the_charger_with_sleep_off_is_fine() {
        let power = parse(BATT_ON_AC, &custom(0));
        assert_eq!(
            power,
            Power {
                on_battery: false,
                ac_sleep_minutes: Some(0)
            }
        );
        let result = finding(&power);
        assert!(result.ok && !result.warning);
    }

    #[test]
    fn battery_power_warns_with_the_charger_fix() {
        let power = parse(BATT_ON_BATTERY, &custom(0));
        assert!(power.on_battery);
        let result = finding(&power);
        assert!(result.warning);
        let line = result.line();
        assert!(line.contains("runs on battery"));
        assert!(line.contains("sudo pmset -c sleep 0"));
    }

    #[test]
    fn a_charger_profile_that_sleeps_warns_and_reads_only_the_ac_section() {
        let power = parse(BATT_ON_AC, &custom(1));
        assert_eq!(power.ac_sleep_minutes, Some(1));
        let result = finding(&power);
        assert!(result.warning);
        assert!(result.line().contains("sleeps the system after 1 min"));
        // The battery profile's `sleep 1` alone is not a problem on the charger.
        assert_eq!(parse(BATT_ON_AC, &custom(0)).ac_sleep_minutes, Some(0));
    }
}
