//! The app's telemetry hooks, which the feed holds: started with both switches off they write
//! nothing, a saved setting that turns a switch on makes the install id, and the flush at exit
//! writes what was queued to the spool.

use std::path::PathBuf;

use app_client::command::Request;
use app_client::settings::Settings;
use app_client::{Failure, Input};
use beryl_client::app::telemetry::{Hooks, Kind, marker, write_failed};
use beryl_session::protocol::{OutcomeView, Stall};
use beryl_telemetry::{Urls, identity};
use serde_json::json;

/// A fresh data folder, removed when the guard drops.
struct DataDir(PathBuf);

impl Drop for DataDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn data_dir(name: &str) -> DataDir {
    let path = std::env::temp_dir().join(format!(
        "beryl-client-telemetry-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    DataDir(path)
}

/// Analytics sent to a port nothing listens on, so that what is written stays in the spool.
fn unreachable() -> Urls {
    Urls {
        posthog_host: "http://127.0.0.1:9".to_owned(),
        posthog_key: "phc_test".to_owned(),
        ..Urls::none()
    }
}

/// The Analytics prompt answered, with gameplay logs on.
fn logs_on() -> Settings {
    Settings {
        analytics_answered: true,
        collect_gameplay_logs: true,
        ..Settings::default()
    }
}

#[test]
fn with_both_switches_off_nothing_is_written_until_a_saved_setting_turns_one_on() {
    let data = data_dir("off");
    let mut hooks = Hooks::start(data.0.clone(), Some(&Settings::default()), unreachable());
    let telemetry = hooks.telemetry().unwrap();
    telemetry.record_analytics(json!({ "event": "e", "distinct_id": "d" }));
    hooks.flush();
    assert!(!data.0.join("telemetry").exists());
    assert_eq!(hooks.telemetry().unwrap().install_id(), None);

    let settings = logs_on();
    hooks.request(&Request::SaveSettings(settings));
    assert!(identity::path(&data.0).exists());
    assert!(hooks.telemetry().unwrap().install_id().is_some());
}

#[test]
fn the_flush_at_exit_writes_queued_events_to_the_spool() {
    let data = data_dir("exit");
    let settings = logs_on();
    let hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    let telemetry = hooks.telemetry().unwrap();
    telemetry.record_analytics(json!({ "event": "e", "distinct_id": "d" }));
    // Events wait in memory for 30 seconds or 50 events, unless a flush writes them.
    assert_eq!(telemetry.spool_folder().entries().len(), 0);
    hooks.flush();
    assert_eq!(telemetry.spool_folder().entries().len(), 1);
}

#[test]
fn the_marker_is_present_while_running_and_absent_after_exiting() {
    let data = data_dir("marker");
    let settings = logs_on();
    let hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    assert!(hooks.last_run_clean());
    assert!(marker(&data.0).exists());
    hooks.exiting();
    assert!(!marker(&data.0).exists());

    let again = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    assert!(again.last_run_clean());
}

#[test]
fn a_marker_left_behind_reports_the_last_run_as_not_clean() {
    let data = data_dir("unclean");
    let settings = logs_on();
    let first = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    assert!(marker(&data.0).exists());
    // The run ends without `exiting`, as when the process is killed.
    drop(first);

    let second = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    assert!(!second.last_run_clean());
}

#[test]
fn with_both_switches_off_no_marker_is_written() {
    let data = data_dir("marker-off");
    let hooks = Hooks::start(data.0.clone(), Some(&Settings::default()), unreachable());
    assert!(!marker(&data.0).exists());
    hooks.exiting();
    assert!(!data.0.join("telemetry").exists());
}

/// Every event named `error` that the run's spool holds after a flush, as the properties the
/// event carries.
fn error_events(hooks: &Hooks) -> Vec<serde_json::Map<String, serde_json::Value>> {
    fn collect(value: &serde_json::Value, found: &mut Vec<serde_json::Value>) {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("event").is_some_and(|name| name == "error") {
                    found.push(value.clone());
                }
                map.values().for_each(|inner| collect(inner, found));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|inner| collect(inner, found)),
            _ => {}
        }
    }
    hooks.flush();
    let folder = hooks.telemetry().unwrap().spool_folder();
    let mut found = Vec::new();
    for entry in folder.entries() {
        let item = folder.read(&entry).unwrap();
        collect(&serde_json::from_slice(&item.body).unwrap(), &mut found);
    }
    found
        .iter()
        .map(|event| event["properties"].as_object().unwrap().clone())
        .collect()
}

#[test]
fn two_failed_writes_in_one_run_send_one_save_failed_event() {
    let _guard = super::write_failures::hook_lock();
    let data = data_dir("save-failed");
    let settings = logs_on();
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    write_failed("ledger");
    write_failed("replay");
    hooks.input(&Input::Failure(Failure::SettingsReset));
    let events = error_events(&hooks);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["kind"], "save_failed");
    assert_eq!(events[0]["code"], "2");
    assert_eq!(hooks.errors_seen().get(Kind::SaveFailed), 2);
}

#[test]
fn an_unrestored_save_sends_resume_failed_and_save_moved_aside_once() {
    let data = data_dir("resume");
    let settings = logs_on();
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    hooks.input(&Input::Failure(Failure::SaveNotRestored));
    hooks.input(&Input::Failure(Failure::SaveNotRestored));
    let mut kinds: Vec<String> = error_events(&hooks)
        .iter()
        .map(|event| event["kind"].as_str().unwrap().to_owned())
        .collect();
    kinds.sort();
    assert_eq!(kinds, ["resume_failed", "save_moved_aside"]);
}

#[test]
fn fifty_failed_images_send_one_image_failed_and_a_stall_sends_one_stall() {
    let data = data_dir("images");
    let settings = logs_on();
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    hooks.game_over(
        &OutcomeView::Stalled {
            reason: Stall::Turns,
        },
        50,
    );
    let events = error_events(&hooks);
    let mut kinds: Vec<&str> = events
        .iter()
        .map(|event| event["kind"].as_str().unwrap())
        .collect();
    kinds.sort_unstable();
    assert_eq!(kinds, ["image_failed", "stall"]);
    assert_eq!(hooks.errors_seen().get(Kind::ImageFailed), 50);
    assert_eq!(hooks.errors_seen().get(Kind::Stall), 1);
}

#[test]
fn error_events_carry_only_a_kind_and_a_code_beside_the_common_properties() {
    let _guard = super::write_failures::hook_lock();
    let data = data_dir("keys");
    let settings = logs_on();
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    write_failed("deck");
    hooks.input(&Input::Failure(Failure::SaveNotRestored));
    hooks.game_over(
        &OutcomeView::Stalled {
            reason: Stall::Capacity,
        },
        3,
    );
    let events = error_events(&hooks);
    assert_eq!(events.len(), 5);
    let home = std::env::temp_dir().to_string_lossy().into_owned();
    for event in &events {
        assert!(
            event["code"]
                .as_str()
                .unwrap()
                .chars()
                .all(|c| c.is_ascii_digit())
        );
        assert!(
            !serde_json::Value::Object(event.clone())
                .to_string()
                .contains(&home)
        );
        assert!(!event.contains_key("path") && !event.contains_key("message"));
    }
}
