//! The `update_applied` and `update_failed` events. The host swaps versions and falls back from a
//! bad one in another process, and records the result only in `update/current.json`, so each
//! start compares that file with what the previous start saw (`<data>/telemetry/update_seen`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vellum_telemetry::{Consent, Event, Telemetry};
use vellum_update::{Current, Layout};

/// What the last start saw of the install: the version it ran and the versions marked bad.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Seen {
    running: String,
    bad: Vec<String>,
}

fn seen_file(data: &Path) -> PathBuf {
    data.join("telemetry").join("update_seen")
}

/// The events for a start that runs `running` over an install that `current.json` describes
/// as `current`, when the last start saw `seen`. Each version newly marked bad is a failed
/// update, and a start that runs a different version than the last one, when none failed,
/// is an applied update.
fn outcomes(seen: &Seen, current: &Current, running: &str) -> Vec<Event> {
    let mut events: Vec<Event> = current
        .bad
        .iter()
        .filter(|sha| !seen.bad.contains(sha))
        .map(|sha| Event::update_failed(running, sha, "marked_bad"))
        .collect();
    if events.is_empty() && seen.running != running {
        events.push(Event::update_applied(&seen.running, running));
    }
    events
}

/// Records the update outcomes observed at launch and saves the new checkpoint. While the
/// Analytics answer is pending, the caller holds the checkpoint and saves it on Yes.
pub(super) fn observe(telemetry: &Telemetry, running: &str, consent: Consent) -> Option<Seen> {
    if !telemetry.urls().analytics_on() || (consent.asked && !consent.gameplay_logs) {
        return None;
    }
    let data = telemetry.data();
    let current = Current::read(&Layout::new(data).current_file()).ok()??;
    let file = seen_file(data);
    let seen: Option<Seen> = std::fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    if let Some(seen) = &seen {
        for event in outcomes(seen, &current, running) {
            telemetry.record(&event);
        }
    }
    let now = Seen {
        running: running.to_owned(),
        bad: current.bad,
    };
    if seen.as_ref() == Some(&now) {
        return None;
    }
    if consent.asked {
        now.save(data);
        return None;
    }
    Some(now)
}

impl Seen {
    pub(super) fn save(&self, data: &Path) {
        let file = seen_file(data);
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = std::fs::create_dir_all(file.parent().unwrap_or(data));
            let _ = vellum_update::write_atomic(&file, &bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(running: &str, bad: &[&str]) -> Seen {
        Seen {
            running: running.into(),
            bad: bad.iter().map(|sha| (*sha).into()).collect(),
        }
    }

    fn current(bad: &[&str]) -> Current {
        let mut current = Current::new("b".into(), 2, "public".into());
        current.bad = bad.iter().map(|sha| (*sha).into()).collect();
        current
    }

    fn names(events: &[Event]) -> Vec<&'static str> {
        events.iter().map(Event::name).collect()
    }

    #[test]
    fn a_new_version_running_is_an_applied_update() {
        let events = outcomes(&seen("a", &[]), &current(&[]), "b");
        assert_eq!(names(&events), ["update_applied"]);
    }

    #[test]
    fn a_version_newly_marked_bad_is_a_failed_update_not_an_applied_one() {
        let events = outcomes(&seen("a", &[]), &current(&["b"]), "a");
        assert_eq!(names(&events), ["update_failed"]);
    }

    #[test]
    fn an_unchanged_install_sends_nothing() {
        assert!(outcomes(&seen("b", &["x"]), &current(&["x"]), "b").is_empty());
    }
}
