//! The app's telemetry hooks, which the feed holds: started with both switches off they write
//! nothing, a saved setting that turns a switch on makes the install id, and the flush at exit
//! writes what was queued to the spool.

use std::io::Read as _;
use std::path::PathBuf;

use app_client::command::{Request, SessionCommand};
use app_client::settings::Settings;
use app_client::{Failure, Input};
use beryl_client::app::telemetry::{Hooks, Kind, marker, write_failed};
use beryl_client::field::{GameMeasures, Percentiles};
use beryl_protocol::StartRequest;
use beryl_session::SessionId;
use beryl_session::protocol::{LossReason, OutcomeView, Side, Stall};
use beryl_telemetry::{Urls, identity};
use flate2::read::GzDecoder;
use serde_json::json;

/// A fresh data folder, removed when the guard drops.
pub(super) struct DataDir(pub(super) PathBuf);

impl Drop for DataDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn data_dir(name: &str) -> DataDir {
    let path = std::env::temp_dir().join(format!(
        "beryl-client-telemetry-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    DataDir(path)
}

/// Analytics sent to a port nothing listens on, so that what is written stays in the spool.
pub(super) fn unreachable() -> Urls {
    Urls {
        posthog_host: "http://127.0.0.1:9".to_owned(),
        posthog_key: "phc_test".to_owned(),
        ..Urls::none()
    }
}

/// The Analytics prompt answered, with gameplay logs on.
pub(super) fn logs_on() -> Settings {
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
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());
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
    let mut hooks = Hooks::start(data.0.clone(), Some(&Settings::default()), unreachable());
    assert!(!marker(&data.0).exists());
    hooks.exiting();
    assert!(!data.0.join("telemetry").exists());
}

/// Every event named `event_name` that the run's spool holds after a flush, as the properties
/// the event carries.
pub(super) fn events_named(
    hooks: &Hooks,
    event_name: &str,
) -> Vec<serde_json::Map<String, serde_json::Value>> {
    fn collect(value: &serde_json::Value, event_name: &str, found: &mut Vec<serde_json::Value>) {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("event").is_some_and(|name| name == event_name) {
                    found.push(value.clone());
                }
                map.values()
                    .for_each(|inner| collect(inner, event_name, found));
            }
            serde_json::Value::Array(items) => items
                .iter()
                .for_each(|inner| collect(inner, event_name, found)),
            _ => {}
        }
    }
    hooks.flush();
    let folder = hooks.telemetry().unwrap().spool_folder();
    let mut found = Vec::new();
    for entry in folder
        .entries()
        .into_iter()
        .filter(|entry| entry.kind == beryl_telemetry::Kind::Analytics)
    {
        let item = folder.read(&entry).unwrap();
        collect(
            &serde_json::from_slice(&item.body).unwrap(),
            event_name,
            &mut found,
        );
    }
    found
        .iter()
        .map(|event| event["properties"].as_object().unwrap().clone())
        .collect()
}

/// Every event named `error` that the run's spool holds after a flush, as the properties the
/// event carries.
fn error_events(hooks: &Hooks) -> Vec<serde_json::Map<String, serde_json::Value>> {
    events_named(hooks, "error")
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
        SessionId(1),
        &OutcomeView::Stalled {
            reason: Stall::Turns,
        },
        12,
        None,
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
fn a_stalled_game_reports_a_scrubbed_sentry_message_with_crash_report_consent() {
    let _guard = super::write_failures::hook_lock();
    for (name, crash_reports, gameplay_logs) in [
        ("stall-both", true, true),
        ("stall-crash-only", true, false),
        ("stall-logs-only", false, true),
        ("stall-neither", false, false),
    ] {
        let data = data_dir(name);
        let settings = Settings {
            analytics_answered: true,
            collect_crash_reports: crash_reports,
            collect_gameplay_logs: gameplay_logs,
            ..Settings::default()
        };
        let urls = Urls {
            sentry_dsn: "http://key@127.0.0.1:9/1".to_owned(),
            ..unreachable()
        };
        let mut hooks = Hooks::start(data.0.clone(), Some(&settings), urls);
        let replay = data.0.join("game.json");
        std::fs::write(
            &replay,
            json!({ "seed": 42, "path": data.0.join("save.json") }).to_string(),
        )
        .unwrap();
        hooks.telemetry().unwrap().set_replay(Some(replay));
        hooks.game_over(
            SessionId(1),
            &OutcomeView::Stalled {
                reason: Stall::Turns,
            },
            12,
            None,
            0,
        );

        let events = error_events(&hooks);
        assert_eq!(events.len(), usize::from(gameplay_logs), "{name}");
        if gameplay_logs {
            assert_eq!(events[0]["kind"], "stall");
            assert_eq!(events[0]["code"], "2");
        }

        let spool = hooks.telemetry().unwrap().spool_folder();
        let envelopes: Vec<_> = spool
            .entries()
            .into_iter()
            .filter(|entry| entry.kind == beryl_telemetry::Kind::Envelope)
            .collect();
        assert_eq!(envelopes.len(), usize::from(crash_reports), "{name}");
        if let Some(entry) = envelopes.first() {
            assert_stall_envelope(&spool.read(entry).unwrap().body);
        }
        assert!(
            beryl_telemetry::State::load(&data.0).crashes.is_empty(),
            "the stall used the daily crash allowance"
        );
    }
}

fn assert_stall_envelope(bytes: &[u8]) {
    let mut lines = bytes.splitn(5, |&byte| byte == b'\n');
    let envelope: serde_json::Value = serde_json::from_slice(lines.next().unwrap()).unwrap();
    let header: serde_json::Value = serde_json::from_slice(lines.next().unwrap()).unwrap();
    let event: serde_json::Value = serde_json::from_slice(lines.next().unwrap()).unwrap();
    assert_eq!(header["type"], "event");
    assert_eq!(envelope["event_id"], event["event_id"]);
    assert_eq!(event["message"], "Beryl game stalled");
    assert_eq!(event["level"], "warning");
    assert_eq!(event["tags"]["stall_code"], "2");
    assert!(event.get("exception").is_none());
    assert!(event.get("threads").is_none());

    let attachment: serde_json::Value = serde_json::from_slice(lines.next().unwrap()).unwrap();
    assert_eq!(attachment["type"], "attachment");
    assert_eq!(attachment["filename"], "replay.json.gz");
    let compressed = lines.next().unwrap().strip_suffix(b"\n").unwrap();
    assert_eq!(attachment["length"], compressed.len());
    let mut replay = String::new();
    GzDecoder::new(compressed)
        .read_to_string(&mut replay)
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&replay).unwrap(),
        json!({ "seed": 42, "path": "save.json" })
    );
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
        SessionId(1),
        &OutcomeView::Stalled {
            reason: Stall::Capacity,
        },
        4,
        None,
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

#[test]
fn match_started_sends_built_in_decks_or_custom_effort_and_game_id_and_skips_resumed() {
    let data = data_dir("match-started");
    let settings = logs_on();
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());

    hooks.command(&SessionCommand::Start(StartRequest {
        agent: beryl_search::CHAMPION.to_owned(),
        seed: Some(1),
        fair: false,
        deck: "forgetful-fish".to_owned(),
        work: Some(20_000_000),
    }));
    hooks.input(&Input::GameStarted {
        session: SessionId(1),
        game: Some("100.000000001-1".to_owned()),
        resumed: false,
    });

    // A player's own deck name is never sent: unknown keys become "custom".
    hooks.command(&SessionCommand::Start(StartRequest {
        agent: beryl_search::CHAMPION.to_owned(),
        seed: Some(2),
        fair: false,
        deck: "my-secret-brew".to_owned(),
        work: None,
    }));
    hooks.input(&Input::GameStarted {
        session: SessionId(2),
        game: None,
        resumed: false,
    });

    // A resumed game never sends `match_started`.
    hooks.input(&Input::GameStarted {
        session: SessionId(3),
        game: Some("100.000000003-3".to_owned()),
        resumed: true,
    });

    let started = events_named(&hooks, "match_started");
    assert_eq!(started.len(), 2);
    assert_eq!(
        started[0]["decks"],
        json!(["forgetful-fish", "forgetful-fish"])
    );
    assert_eq!(started[0]["effort"], "50");
    assert_eq!(started[0]["game"], "100.000000001-1");
    assert_eq!(started[1]["decks"], json!(["custom", "custom"]));
    assert_eq!(started[1]["effort"], "75");
    assert!(!started[1].contains_key("game"));
}

#[test]
fn game_finished_sends_measures_errors_and_game_id() {
    let data = data_dir("game-finished");
    let settings = logs_on();
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());

    hooks.input(&Input::GameStarted {
        session: SessionId(1),
        game: Some("200.000000001-7".to_owned()),
        resumed: false,
    });
    let measures = GameMeasures {
        frame_ms: Some(Percentiles {
            p50: 4.1,
            p95: 8.2,
            p99: 12.3,
            max: 16.0,
        }),
        late_frames: 3,
        ai_think_ms: Some(Percentiles {
            p50: 100.0,
            p95: 250.0,
            p99: 400.0,
            max: 500.0,
        }),
        ai_wall_ms: Some(Percentiles {
            p50: 110.0,
            p95: 260.0,
            p99: 410.0,
            max: 520.0,
        }),
        peak_memory_bytes: Some(256 * 1024 * 1024),
        first_frame_ms: Some(300.0),
    };
    hooks.game_over(
        SessionId(1),
        &OutcomeView::Win {
            winner: Side::You,
            reason: LossReason::Life,
            by: None,
        },
        9,
        Some(&measures),
        2,
    );

    let finished = events_named(&hooks, "game_finished");
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["result"], "win");
    assert_eq!(finished[0]["turns"], 9);
    assert!(finished[0]["duration_s"].as_f64().is_some());
    assert_eq!(finished[0]["frame_ms"], json!([4.1, 8.2, 12.3]));
    assert_eq!(finished[0]["late_frames"], 3);
    assert_eq!(
        finished[0]["decision_thinking_ms"],
        json!([100.0, 250.0, 400.0, 500.0])
    );
    assert_eq!(
        finished[0]["decision_wall_ms"],
        json!([110.0, 260.0, 410.0, 520.0])
    );
    assert_eq!(finished[0]["peak_memory_mb"], 256);
    assert_eq!(finished[0]["errors"], json!({ "image_failed": 2 }));
    assert_eq!(finished[0]["game"], "200.000000001-7");
}

#[test]
fn game_finished_omits_missing_fields_and_reports_outcomes() {
    let data = data_dir("game-finished-sparse");
    let settings = logs_on();
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());

    let sparse = GameMeasures {
        frame_ms: None,
        late_frames: 0,
        ai_think_ms: None,
        ai_wall_ms: None,
        peak_memory_bytes: None,
        first_frame_ms: None,
    };
    hooks.game_over(
        SessionId(2),
        &OutcomeView::Win {
            winner: Side::Opponent,
            reason: LossReason::Concede,
            by: None,
        },
        3,
        Some(&sparse),
        0,
    );
    hooks.game_over(SessionId(3), &OutcomeView::Draw, 15, None, 0);
    hooks.game_over(
        SessionId(4),
        &OutcomeView::Stalled {
            reason: Stall::Turns,
        },
        40,
        None,
        0,
    );

    let finished = events_named(&hooks, "game_finished");
    assert_eq!(finished.len(), 3);
    assert_eq!(finished[0]["result"], "concession");
    assert_eq!(finished[0]["late_frames"], 0);
    assert_eq!(finished[0]["errors"], json!({}));
    for absent in [
        "frame_ms",
        "decision_thinking_ms",
        "decision_wall_ms",
        "peak_memory_mb",
        "game",
    ] {
        assert!(
            !finished[0].contains_key(absent),
            "{absent} should be absent"
        );
    }

    assert_eq!(finished[1]["result"], "draw");
    assert!(!finished[1].contains_key("late_frames"));
    assert_eq!(finished[2]["result"], "stalled");
    assert_eq!(finished[2]["errors"], json!({ "stall": 1 }));
}

#[test]
fn match_and_game_events_are_not_sent_when_switches_are_off() {
    let data = data_dir("match-off");
    let mut hooks = Hooks::start(data.0.clone(), Some(&Settings::default()), unreachable());
    hooks.command(&SessionCommand::Start(StartRequest {
        agent: beryl_search::CHAMPION.to_owned(),
        seed: Some(1),
        fair: false,
        deck: "wu-control".to_owned(),
        work: None,
    }));
    hooks.input(&Input::GameStarted {
        session: SessionId(1),
        game: Some("100-1".to_owned()),
        resumed: false,
    });
    hooks.game_over(SessionId(1), &OutcomeView::Draw, 5, None, 0);
    hooks.flush();
    assert!(!data.0.join("telemetry").exists());
}

#[test]
fn queue_reports_spools_a_saved_bug_report_even_with_switches_off() {
    let data = data_dir("bug-queue");
    let bugs = data.0.join("bugs");
    let report = bugs.join("20260401-120000-hook");
    std::fs::create_dir_all(&report).unwrap();
    std::fs::write(report.join("report.md"), "# Bug\nSomething broke.\n").unwrap();

    let worker_urls = Urls {
        worker_base: "http://127.0.0.1:9".to_owned(),
        ..Urls::none()
    };
    let hooks = Hooks::start(data.0.clone(), Some(&Settings::default()), worker_urls);
    hooks.queue_reports(&bugs);
    hooks.flush();

    let spool = hooks.telemetry().unwrap().spool_folder();
    let entries = spool.entries();
    assert_eq!(entries.len(), 1);
    let item = spool.read(&entries[0]).unwrap();
    assert_eq!(item.kind, beryl_telemetry::Kind::Bundle);
    assert_eq!(
        item.headers.get("report").map(String::as_str),
        Some("20260401-120000-hook")
    );
    assert_eq!(item.headers.get("commit").map(String::len), Some(40));
    assert_eq!(item.headers.get("install"), None);
}

#[test]
fn a_client_given_canary_channel_reports_canary_as_the_environment() {
    let _guard = super::write_failures::hook_lock();
    let data = data_dir("channel-canary");
    let settings = logs_on();
    let mut hooks = Hooks::start_on_channel(
        data.0.clone(),
        Some(&settings),
        unreachable(),
        Some("canary"),
    );
    hooks.input(&Input::Failure(Failure::SaveNotRestored));
    let events = error_events(&hooks);
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event["channel"] == "canary"));
}

#[test]
fn a_client_given_no_channel_reports_development_as_the_environment() {
    let _guard = super::write_failures::hook_lock();
    let data = data_dir("channel-none");
    let settings = logs_on();
    let mut hooks = Hooks::start_on_channel(data.0.clone(), Some(&settings), unreachable(), None);
    hooks.input(&Input::Failure(Failure::SaveNotRestored));
    let events = error_events(&hooks);
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event["channel"] == "development"));
}

/// The `current.json` of an install that runs `current` and has marked `bad` versions bad.
fn write_install(data: &std::path::Path, current: &str, bad: &[&str]) {
    let layout = beryl_update::Layout::new(data);
    let mut file = beryl_update::Current::new(current.to_owned(), 2, "public".to_owned());
    file.bad = bad.iter().map(|sha| (*sha).to_owned()).collect();
    std::fs::create_dir_all(layout.current_file().parent().unwrap()).unwrap();
    std::fs::write(layout.current_file(), serde_json::to_vec(&file).unwrap()).unwrap();
}

#[test]
fn a_start_after_a_swap_sends_update_applied_and_after_a_fallback_update_failed() {
    let data = data_dir("update-outcomes");
    let settings = logs_on();
    let commit = env!("BERYL_COMMIT");
    // The first start has nothing to compare with.
    write_install(&data.0, commit, &[]);
    let first = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    assert!(events_named(&first, "update_applied").is_empty());
    drop(first);

    // The host swapped to another version: the saved last-seen one differs from this build.
    let seen = data.0.join("telemetry").join("update_seen");
    std::fs::write(&seen, json!({ "running": "old", "bad": [] }).to_string()).unwrap();
    let second = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    let applied = events_named(&second, "update_applied");
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0]["from"], "old");
    assert_eq!(applied[0]["to"], commit);
    drop(second);

    // A version failed its trial: it is newly in the bad list and the app fell back.
    write_install(&data.0, commit, &["newer"]);
    let third = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    let failed = events_named(&third, "update_failed");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["to"], "newer");
    assert_eq!(failed[0]["from"], commit);
    drop(third);

    // Nothing changed, so nothing more is sent: the spool still holds just the earlier events.
    let fourth = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    assert_eq!(events_named(&fourth, "update_failed").len(), 1);
    assert_eq!(events_named(&fourth, "update_applied").len(), 1);
}

#[test]
fn opening_with_the_renderers_adapter_label_sets_the_backend_property() {
    let data = data_dir("backend");
    let settings = logs_on();
    let mut hooks = Hooks::start(data.0.clone(), Some(&settings), unreachable());
    hooks.opened(
        &beryl_host::Opened {
            display_hz: 60.0,
            adapter: "Apple M2 (Metal)".to_owned(),
        },
        None,
        None,
    );
    hooks.command(&SessionCommand::Start(StartRequest {
        agent: beryl_search::CHAMPION.to_owned(),
        seed: Some(1),
        fair: false,
        deck: "forgetful-fish".to_owned(),
        work: None,
    }));
    hooks.input(&Input::GameStarted {
        session: SessionId(1),
        game: None,
        resumed: false,
    });
    let started = events_named(&hooks, "match_started");
    assert_eq!(started[0]["adapter_name"], "Apple M2");
    assert_eq!(started[0]["adapter_backend"], "metal");
}

/// Real match telemetry, from a fresh data folder: the install ID and spool appear only after
/// the Analytics prompt is answered Yes, and the match's events carry the common properties
/// through game over.
#[test]
fn a_played_game_sends_its_events_with_common_properties_only_after_yes() {
    let data = data_dir("played");
    let mut hooks = Hooks::start(data.0.clone(), Some(&Settings::default()), unreachable());
    hooks.opened(
        &beryl_host::Opened {
            display_hz: 60.0,
            adapter: "Test GPU (Vulkan)".to_owned(),
        },
        None,
        None,
    );
    // Unanswered: nothing is written and there is no install ID.
    assert!(hooks.telemetry().unwrap().install_id().is_none());
    assert!(!identity::path(&data.0).exists());

    hooks.request(&Request::SaveSettings(logs_on()));
    assert!(identity::path(&data.0).exists());
    hooks.command(&SessionCommand::Start(StartRequest {
        agent: beryl_search::CHAMPION.to_owned(),
        seed: Some(1),
        fair: false,
        deck: "forgetful-fish".to_owned(),
        work: None,
    }));
    hooks.input(&Input::GameStarted {
        session: SessionId(1),
        game: Some("300.000000001-1".to_owned()),
        resumed: false,
    });
    hooks.game_over(
        SessionId(1),
        &OutcomeView::Win {
            winner: Side::You,
            reason: LossReason::Life,
            by: None,
        },
        7,
        None,
        0,
    );
    for name in ["consent_answered", "match_started", "game_finished"] {
        let events = events_named(&hooks, name);
        assert_eq!(events.len(), 1, "{name}");
        assert_eq!(events[0]["adapter_backend"], "vulkan", "{name}");
        assert_eq!(events[0]["adapter_name"], "Test GPU", "{name}");
    }
    assert!(
        !hooks
            .telemetry()
            .unwrap()
            .spool_folder()
            .entries()
            .is_empty()
    );
}

/// Answers one request with 201 and the Worker id `wrk-9`, then stops listening.
fn worker_that_accepts() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        // The request is a header and a ZIP body; read until the stream goes quiet.
        stream
            .set_read_timeout(Some(std::time::Duration::from_millis(300)))
            .unwrap();
        let mut sink = [0u8; 4096];
        while stream.read(&mut sink).is_ok_and(|n| n > 0) {}
        let body = r#"{"id":"wrk-9"}"#;
        let _ = write!(
            stream,
            "HTTP/1.1 201 Created\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
    });
    origin
}

#[test]
fn an_accepted_report_reaches_the_report_list_with_its_time_and_worker_id() {
    let data = data_dir("report-list");
    let bugs = data.0.join("bugs");
    let report = bugs.join("20260401-120000-list");
    std::fs::create_dir_all(&report).unwrap();
    std::fs::write(report.join("report.md"), "# Bug\nSomething broke.\n").unwrap();
    let urls = Urls {
        worker_base: worker_that_accepts(),
        ..Urls::none()
    };
    let mut hooks = Hooks::start(data.0.clone(), Some(&Settings::default()), urls);
    // Nothing has been answered yet, so the list has nothing to show.
    assert_eq!(hooks.report_receipts(), None);

    hooks.queue_reports(&bugs);
    let start = std::time::Instant::now();
    let input = loop {
        if let Some(input) = hooks.report_receipts() {
            break input;
        }
        assert!(
            start.elapsed().as_secs() < 30,
            "no receipt reached the list"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let Input::ReportReceipts(receipts) = input else {
        panic!("expected the receipts");
    };
    assert_eq!(receipts.len(), 1);
    assert!(receipts[0].accepted);
    assert_eq!(receipts[0].worker_id, "wrk-9");
    // `YYYY-MM-DD HH:MM`.
    assert_eq!(receipts[0].when.len(), 16, "{}", receipts[0].when);
    assert_eq!(
        hooks.report_receipts(),
        None,
        "the same receipts are not sent twice"
    );
}
