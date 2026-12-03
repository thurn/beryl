//! The app's telemetry hooks, which the feed holds: started with both switches off they write
//! nothing, a saved setting that turns a switch on makes the install id, and the flush at exit
//! writes what was queued to the spool.

use std::path::PathBuf;

use app_client::command::Request;
use app_client::settings::Settings;
use beryl_client::app::telemetry::{Hooks, marker};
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
