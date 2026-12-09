//! Startup search scheduling through the live session's command queue.

use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use app_client::Input;
use app_client::settings::Settings;
use vellum_client::session::{Commands, Live, spawn};
use vellum_host::{Class, Inbox};
use vellum_search::calibrate::Calibration;
use vellum_shell::Dirs;
use vellum_telemetry::facts::Facts;

const RESULT: Calibration = Calibration {
    steps_per_second: 6_000_000.0,
    level: 60,
};
const WAIT: Duration = Duration::from_secs(10);

fn dirs(path: &Path) -> Dirs {
    Dirs {
        data: path.to_owned(),
        logs: path.join("logs"),
        bugs: path.join("bugs"),
    }
}

fn machine_settings() -> Settings {
    let facts = Facts::machine();
    Settings {
        calibrated_effort: Some(RESULT.level),
        calibrated_brand: Some(facts.cpu_brand.unwrap_or_default()),
        calibrated_cores: Some(facts.cores.unwrap_or_default()),
        ..Settings::default()
    }
}

fn launch(make: impl FnOnce(Inbox) -> Live + Send + 'static) -> (Commands, Receiver<Input>) {
    let (sender, inputs) = channel();
    let inbox = Inbox::new(sender, || true);
    let mut make = Some(make);
    let commands = spawn(
        Class::Utility,
        {
            let inbox = inbox.clone();
            move || make.take().expect("the session starts once")(inbox.clone())
        },
        inbox,
    );
    while !matches!(
        inputs
            .recv_timeout(WAIT)
            .expect("the session announces the start screen"),
        Input::Agents(_)
    ) {}
    (commands, inputs)
}

#[test]
fn a_fresh_profile_calibrates_once_after_the_start_screen_is_ready() {
    let directory = tempfile::tempdir().unwrap();
    let dirs = dirs(directory.path());
    let expected = machine_settings();
    let (started, calls) = channel();
    let (mut commands, inputs) = launch(move |inbox| {
        Live::new(Some(dirs), inbox).calibrating(
            None,
            None,
            Box::new(move || {
                started.send(()).unwrap();
                Some(RESULT)
            }),
        )
    });
    assert!(calls.try_recv().is_err());
    commands.start_screen_ready();
    commands.start_screen_ready();
    let result = inputs.recv_timeout(WAIT).expect("the calibration result");
    assert_eq!(
        result,
        Input::Calibrated {
            level: RESULT.level,
            brand: expected.calibrated_brand.unwrap(),
            cores: expected.calibrated_cores.unwrap(),
        }
    );
    commands.close();
    assert_eq!(calls.into_iter().count(), 1);
}

fn assert_recalibrates(settings: Settings) {
    let directory = tempfile::tempdir().unwrap();
    let dirs = dirs(directory.path());
    let (mut commands, inputs) = launch(move |inbox| {
        Live::new(Some(dirs), inbox).calibrating(Some(&settings), None, Box::new(|| Some(RESULT)))
    });
    commands.start_screen_ready();
    assert!(matches!(
        inputs.recv_timeout(WAIT).expect("the calibration result"),
        Input::Calibrated { level: 60, .. }
    ));
    commands.close();
}

#[test]
fn a_different_processor_recalibrates() {
    let mut settings = machine_settings();
    settings
        .calibrated_brand
        .as_mut()
        .unwrap()
        .push_str(" (old)");
    assert_recalibrates(settings);
}

#[test]
fn a_different_core_count_recalibrates() {
    let mut settings = machine_settings();
    settings.calibrated_cores = settings.calibrated_cores.map(|cores| cores ^ 1);
    assert_recalibrates(settings);
}

fn assert_skips(
    settings: Option<Settings>,
    configure: impl FnOnce(Inbox) -> Live + Send + 'static,
) {
    let (called, calls) = channel();
    let (mut commands, inputs) = launch(move |inbox| {
        configure(inbox).calibrating(
            settings.as_ref(),
            None,
            Box::new(move || {
                called.send(()).unwrap();
                Some(RESULT)
            }),
        )
    });
    commands.start_screen_ready();
    assert_eq!(
        calls.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
    commands.close();
    assert!(
        !inputs
            .try_iter()
            .any(|input| matches!(input, Input::Calibrated { .. }))
    );
}

#[test]
fn a_matching_calibration_skips_the_search() {
    let directory = tempfile::tempdir().unwrap();
    let dirs = dirs(directory.path());
    assert_skips(Some(machine_settings()), move |inbox| {
        Live::new(Some(dirs), inbox)
    });
}

#[test]
fn a_run_without_a_data_folder_skips_the_search() {
    assert_skips(None, |inbox| Live::new(None, inbox));
}

#[test]
fn an_agent_run_skips_the_search() {
    let directory = tempfile::tempdir().unwrap();
    let dirs = dirs(directory.path());
    assert_skips(None, move |inbox| {
        Live::new(Some(dirs), inbox)
            .played_by("random", "random", vellum_protocol::DECKS[0].key, 1)
            .expect("a known deck")
    });
}

#[test]
fn replay_and_table_runs_skip_the_search() {
    let directory = tempfile::tempdir().unwrap();
    let replay = directory.path().join("replay.json");
    let table = directory.path().join("table.jsonl");
    let dirs = dirs(directory.path());
    let replay_dirs = dirs.clone();
    assert_skips(None, move |inbox| {
        Live::new(Some(replay_dirs), inbox).resuming(replay)
    });
    assert_skips(None, move |inbox| {
        Live::new(Some(dirs), inbox).resuming_table(table)
    });
}

fn assert_no_result(result: Option<Calibration>) {
    let directory = tempfile::tempdir().unwrap();
    let dirs = dirs(directory.path());
    let (called, calls) = channel();
    let (mut commands, inputs) = launch(move |inbox| {
        Live::new(Some(dirs), inbox).calibrating(
            None,
            None,
            Box::new(move || {
                called.send(()).unwrap();
                result
            }),
        )
    });
    commands.start_screen_ready();
    calls.recv_timeout(WAIT).expect("the calibrator ran");
    assert_eq!(
        calls.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
    assert!(inputs.try_recv().is_err());
    commands.close();
}

#[test]
fn a_failed_or_zero_rate_search_sends_no_calibrated_input() {
    assert_no_result(None);
    assert_no_result(Some(Calibration {
        steps_per_second: 0.0,
        ..RESULT
    }));
}

#[test]
fn closing_does_not_wait_for_calibration() {
    let directory = tempfile::tempdir().unwrap();
    let dirs = dirs(directory.path());
    let (release, held) = channel();
    let (started, calls) = channel();
    let (mut commands, inputs) = launch(move |inbox| {
        Live::new(Some(dirs), inbox).calibrating(
            None,
            None,
            Box::new(move || {
                started.send(()).unwrap();
                held.recv().unwrap();
                Some(RESULT)
            }),
        )
    });
    commands.start_screen_ready();
    calls.recv_timeout(WAIT).expect("the search started");
    let (closed, close) = channel();
    let thread = std::thread::spawn(move || {
        commands.close();
        closed.send(()).unwrap();
    });
    let result = close.recv_timeout(WAIT);
    release.send(()).unwrap();
    thread.join().unwrap();
    result.expect("the session closed while the search was held");
    assert_eq!(
        calls.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
    assert!(inputs.try_recv().is_err(), "a stopped search sent a result");
}
