//! Closing a desktop-mode client leaves no registered thread running and sends no wake after
//! `vellum_client_close` returns. A second client in the same process starts, draws and closes
//! cleanly, including a fresh loopback manual table runtime.

use std::ffi::{CString, c_void};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use app_client::settings::Settings;
use vellum_client::ffi::{
    VELLUM_MODE_COMPUTER, VELLUM_STATUS_FAILED, VELLUM_STATUS_OK, VELLUM_WAKE_NEVER, VellumConfig,
    panic_on_next_call, vellum_client_close, vellum_client_frame, vellum_client_handoff,
    vellum_client_new, vellum_client_offscreen, vellum_client_status, vellum_threads_running,
};
use vellum_protocol::SessionIds;
use vellum_protocol::ipc::{
    Platform, TableHostRequest, TableHostSettings, TableJoinRequest, TableLink,
};
use vellum_table_session::TableEvent;
use vellum_table_session::connections::TableConnections;
use vellum_telemetry::{Caps, Kind, Spool};

struct WakeRecorder {
    calls: AtomicUsize,
    expected_generation: u64,
    wrong_generation: AtomicUsize,
    first: Sender<u64>,
}

#[allow(unsafe_code)]
unsafe extern "C" fn record_wake(context: *mut c_void, generation: u64) {
    // SAFETY: `context` points to a `WakeRecorder` that outlives `vellum_client_close`.
    let recorder = unsafe { &*context.cast::<WakeRecorder>() };
    recorder.calls.fetch_add(1, Ordering::SeqCst);
    if generation != recorder.expected_generation {
        recorder.wrong_generation.fetch_add(1, Ordering::SeqCst);
    }
    let _ = recorder.first.send(generation);
}

fn wait_for_joined_lobby(events: &Receiver<TableEvent>) {
    loop {
        match events
            .recv_timeout(Duration::from_secs(30))
            .expect("both seats receive the joined lobby")
        {
            TableEvent::Lobby(update) => {
                if let Some(view) = update.view
                    && view.seats.iter().all(|seat| seat.name.is_some())
                {
                    return;
                }
            }
            TableEvent::Error(reason) => panic!("manual table failed: {reason:?}"),
            TableEvent::VersionMismatch(reason) => panic!("manual table refused: {reason}"),
            TableEvent::Link(_) => {}
        }
    }
}

fn open_loopback_table(
    dir: &Path,
    link: TableLink,
) -> (
    TableConnections,
    TableConnections,
    Receiver<TableEvent>,
    Receiver<TableEvent>,
) {
    let (host_tx, host_rx) = channel();
    let (guest_tx, guest_rx) = channel();
    let host = TableConnections::new(
        SessionIds::default(),
        dir.join("host"),
        |_| {},
        move |event| {
            let _ = host_tx.send(event);
        },
    )
    .with_iroh_loopback();
    let guest = TableConnections::new(
        SessionIds::default(),
        dir.join("guest"),
        |_| {},
        move |event| {
            let _ = guest_tx.send(event);
        },
    );
    let reply = host
        .host(
            Platform::current(),
            TableHostRequest {
                settings: TableHostSettings {
                    name: "Host".into(),
                    starting_life: None,
                    starting_hand_size: None,
                },
                link,
            },
        )
        .expect("hosting a loopback manual table succeeds");
    guest
        .join(TableJoinRequest {
            invite: reply.invite,
            name: "Guest".into(),
        })
        .expect("joining the loopback manual table succeeds");
    wait_for_joined_lobby(&host_rx);
    wait_for_joined_lobby(&guest_rx);
    (host, guest, host_rx, guest_rx)
}

#[allow(unsafe_code)]
fn run_client_cycle(dir: &Path, generation: u64) {
    let app_dir = dir.join("app");
    std::fs::create_dir_all(&app_dir).expect("app data dir is created");
    let path = CString::new(app_dir.to_string_lossy().as_bytes()).expect("no NUL in path");
    let (first_tx, first_rx) = channel();
    let recorder = WakeRecorder {
        calls: AtomicUsize::new(0),
        expected_generation: generation,
        wrong_generation: AtomicUsize::new(0),
        first: first_tx,
    };
    let config = VellumConfig {
        size: u32::try_from(size_of::<VellumConfig>()).expect("config size fits in u32"),
        fixture: std::ptr::null(),
        data_dir: path.as_ptr(),
        stand_in: c"random".as_ptr(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: c"random".as_ptr(),
        stand_in_seed: generation,
        display_hz: 60.0,
        wake: Some(record_wake),
        context: std::ptr::from_ref(&recorder).cast_mut().cast(),
        mode: VELLUM_MODE_COMPUTER,
        version_dir: std::ptr::null(),
        handoff: std::ptr::null(),
        handoff_len: 0,
        wake_generation: generation,
        channel: std::ptr::null(),
        host_commit: std::ptr::null(),
        host_interface: 0,
        launch_wait_ms: 0,
        host_ms: 0,
    };
    // SAFETY: `config` and its strings live for the call, and `recorder` outlives `close`.
    let app = unsafe { vellum_client_new(&raw const config) };
    assert!(!app.is_null(), "desktop client starts (cycle {generation})");
    // Only a hang reaches this limit: the stand-in game's first view arrives within a second.
    let first_gen = first_rx
        .recv_timeout(Duration::from_secs(120))
        .expect("the stand-in game wakes the host");
    assert_eq!(first_gen, generation);

    // SAFETY: `app` came from `vellum_client_new` and is used on this thread only.
    unsafe {
        assert_eq!(vellum_client_offscreen(app, 1280, 720), VELLUM_STATUS_OK);
    }
    let mut now = 0u64;
    for _ in 0..8 {
        now += 16_666_667;
        // SAFETY: as above.
        unsafe { vellum_client_frame(app, now) };
    }

    // Open both an iroh loopback manual table and a TCP local manual table while the client
    // is running, so every table, link and network runtime thread is active before close.
    let iroh_table = open_loopback_table(&dir.join("iroh"), TableLink::Iroh);
    let tcp_table = open_loopback_table(&dir.join("tcp"), TableLink::Local);

    for _ in 0..4 {
        now += 16_666_667;
        // SAFETY: as above.
        unsafe { vellum_client_frame(app, now) };
    }

    drop(iroh_table);
    drop(tcp_table);

    // SAFETY: `app` came from `vellum_client_new` and is not used after `vellum_client_close`.
    unsafe {
        assert_eq!(vellum_client_status(app), VELLUM_STATUS_OK);
        vellum_client_close(app);
    }
    let wakes_at_close = recorder.calls.load(Ordering::SeqCst);
    assert!(
        wakes_at_close > 0,
        "at least one wake arrived before close (cycle {generation})"
    );
    assert_eq!(
        recorder.wrong_generation.load(Ordering::SeqCst),
        0,
        "every wake carried generation {generation}"
    );
    let left = vellum_host::registry::running();
    assert!(
        left.is_empty(),
        "registered threads were still running after close (cycle {generation}): {left:?}"
    );
    assert_eq!(
        vellum_threads_running(),
        0,
        "vellum_threads_running reports zero after close (cycle {generation})"
    );
    // Confirm no stray thread wakes the host after `vellum_client_close` returned.
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        recorder.calls.load(Ordering::SeqCst),
        wakes_at_close,
        "no wake call may arrive after vellum_client_close returns (cycle {generation})"
    );
}

/// The worker count is process-wide. Run each close test in a process where other tests cannot
/// start a session between a client's close and the assertion that its workers stopped.
fn isolated(test: &str) -> bool {
    isolated_with(test, &[])
}

/// As `isolated`, with the environment variables `env` set in the child process.
fn isolated_with(test: &str, env: &[(&str, &str)]) -> bool {
    const CHILD: &str = "VELLUM_CLOSE_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let output = Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", test])
        .env(CHILD, "1")
        .envs(env.iter().copied())
        .output()
        .expect("the close test runs in a child process");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "the isolated close test failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

#[test]
fn close_leaves_no_threads_and_a_second_client_starts_cleanly() {
    if !isolated("close::close_leaves_no_threads_and_a_second_client_starts_cleanly") {
        return;
    }
    let root = tempfile::tempdir().expect("temp dir for close test");
    run_client_cycle(&root.path().join("first"), 1);
    run_client_cycle(&root.path().join("second"), 2);
}

#[test]
#[allow(unsafe_code)]
fn closing_a_failed_client_stops_all_workers_and_wakes() {
    if !isolated("close::closing_a_failed_client_stops_all_workers_and_wakes") {
        return;
    }
    let root = tempfile::tempdir().expect("temp dir for failed close test");
    let app_dir = root.path().join("failed-app");
    std::fs::create_dir_all(&app_dir).expect("app data dir is created");
    let path = CString::new(app_dir.to_string_lossy().as_bytes()).expect("no NUL in path");
    let (first_tx, first_rx) = channel();
    let generation = 11;
    let recorder = WakeRecorder {
        calls: AtomicUsize::new(0),
        expected_generation: generation,
        wrong_generation: AtomicUsize::new(0),
        first: first_tx,
    };
    let config = VellumConfig {
        size: u32::try_from(size_of::<VellumConfig>()).expect("config size fits in u32"),
        fixture: std::ptr::null(),
        data_dir: path.as_ptr(),
        stand_in: c"random".as_ptr(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: c"random".as_ptr(),
        stand_in_seed: generation,
        display_hz: 60.0,
        wake: Some(record_wake),
        context: std::ptr::from_ref(&recorder).cast_mut().cast(),
        mode: VELLUM_MODE_COMPUTER,
        version_dir: std::ptr::null(),
        handoff: std::ptr::null(),
        handoff_len: 0,
        wake_generation: generation,
        channel: std::ptr::null(),
        host_commit: std::ptr::null(),
        host_interface: 0,
        launch_wait_ms: 0,
        host_ms: 0,
    };
    // SAFETY: `config` and its strings live for the call, and `recorder` outlives `close`.
    let app = unsafe { vellum_client_new(&raw const config) };
    assert!(!app.is_null(), "desktop client starts");
    let first_gen = first_rx
        .recv_timeout(Duration::from_secs(120))
        .expect("the stand-in game wakes the host");
    assert_eq!(first_gen, generation);

    // SAFETY: `app` came from `vellum_client_new` and is used on this thread only.
    unsafe {
        assert_eq!(vellum_client_offscreen(app, 1280, 720), VELLUM_STATUS_OK);
        let mut now = 0u64;
        for _ in 0..8 {
            now += 16_666_667;
            vellum_client_frame(app, now);
        }
        assert!(
            vellum_threads_running() > 0,
            "workers are running before the caught panic"
        );

        panic_on_next_call(app);
        now += 16_666_667;
        let wake = vellum_client_frame(app, now);
        assert_eq!(
            wake.kind, VELLUM_WAKE_NEVER,
            "panicking frame returns NO_WAKE"
        );
        assert_eq!(
            wake.hz.to_bits(),
            0.0_f32.to_bits(),
            "panicking frame requests no frame rate"
        );
        assert_eq!(vellum_client_status(app), VELLUM_STATUS_FAILED);
        assert_eq!(
            vellum_client_offscreen(app, 1280, 720),
            VELLUM_STATUS_FAILED
        );
        assert_eq!(vellum_client_handoff(app, std::ptr::null_mut(), 0), 0);

        vellum_client_close(app);
    }

    let wakes_at_close = recorder.calls.load(Ordering::SeqCst);
    assert!(wakes_at_close > 0, "at least one wake arrived before close");
    assert_eq!(
        recorder.wrong_generation.load(Ordering::SeqCst),
        0,
        "every wake carried generation {generation}"
    );
    let left = vellum_host::registry::running();
    assert!(
        left.is_empty(),
        "registered threads were still running after closing a failed client: {left:?}"
    );
    assert_eq!(
        vellum_threads_running(),
        0,
        "vellum_threads_running reports zero after closing a failed client"
    );
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        recorder.calls.load(Ordering::SeqCst),
        wakes_at_close,
        "no wake call may arrive after closing a failed client"
    );

    // A healthy client still starts, draws and closes cleanly after a failed client closed.
    run_client_cycle(&root.path().join("after-failure"), 12);
}

/// A closed local port: the uploader's requests fail at once, so whatever the client sends
/// stays in the spool for the test to read, and nothing leaves the machine.
const CLOSED_PORT: &str = "http://127.0.0.1:9";

/// The desktop host quits (Cmd+Q, or closing the window) by calling `vellum_client_close` and
/// nothing else. That call must run the exit work that `Feed::exiting` does in the static app:
/// the analytics batch waiting in memory is written to the spool and the `running` marker is
/// removed, so the next launch does not report the quit as a crash.
#[test]
#[allow(unsafe_code)]
fn closing_a_person_client_spools_its_analytics_and_marks_a_clean_exit() {
    if !isolated_with(
        "close::closing_a_person_client_spools_its_analytics_and_marks_a_clean_exit",
        &[
            ("VELLUM_POSTHOG_HOST", CLOSED_PORT),
            ("VELLUM_WORKER_BASE", CLOSED_PORT),
            ("VELLUM_SENTRY_DSN", "http://key@127.0.0.1:9/1"),
        ],
    ) {
        return;
    }
    let root = tempfile::tempdir().expect("temp dir for the exit test");
    let app_dir = root.path().join("app");
    // The player answered the Analytics question with "Yes" in an earlier run.
    vellum_client::settings::save(
        &app_dir,
        Settings {
            analytics_answered: true,
            collect_crash_reports: true,
            collect_gameplay_logs: true,
            ..Settings::default()
        },
        &vellum_client::settings::Unknown::new(),
    )
    .expect("the settings are saved");
    let path = CString::new(app_dir.to_string_lossy().as_bytes()).expect("no NUL in path");
    let config = VellumConfig {
        size: u32::try_from(size_of::<VellumConfig>()).expect("config size fits in u32"),
        fixture: std::ptr::null(),
        data_dir: path.as_ptr(),
        stand_in: std::ptr::null(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: std::ptr::null(),
        stand_in_seed: 0,
        display_hz: 60.0,
        wake: None,
        context: std::ptr::null_mut(),
        mode: VELLUM_MODE_COMPUTER,
        version_dir: std::ptr::null(),
        handoff: std::ptr::null(),
        handoff_len: 0,
        wake_generation: 0,
        channel: std::ptr::null(),
        host_commit: std::ptr::null(),
        host_interface: 0,
        launch_wait_ms: 0,
        host_ms: 0,
    };
    let marker = app_dir.join("telemetry").join("running");
    let spool = Spool::new(&app_dir, Caps::default());
    // SAFETY: `config` and its strings live for the call.
    let app = unsafe { vellum_client_new(&raw const config) };
    assert!(!app.is_null(), "desktop client starts");
    assert!(
        marker.is_file(),
        "a run with gameplay logs on is marked as running"
    );
    // SAFETY: `app` came from `vellum_client_new` and is used on this thread only, and not
    // after `vellum_client_close`.
    unsafe {
        assert_eq!(vellum_client_offscreen(app, 1280, 720), VELLUM_STATUS_OK);
        let mut now = 0u64;
        for _ in 0..8 {
            now += 16_666_667;
            vellum_client_frame(app, now);
        }
        assert_eq!(vellum_client_status(app), VELLUM_STATUS_OK);
        vellum_client_close(app);
    }
    assert!(
        !marker.exists(),
        "closing the client removes the marker, so the next launch reports a clean exit"
    );
    let events: Vec<String> = spool
        .entries()
        .iter()
        .filter(|entry| entry.kind == Kind::Analytics)
        .filter_map(|entry| spool.read(entry))
        .flat_map(|item| {
            let batch: serde_json::Value =
                serde_json::from_slice(&item.body).expect("a batch is JSON");
            batch
                .as_array()
                .expect("a batch is an array")
                .iter()
                .filter_map(|event| event["event"].as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        events.iter().any(|event| event == "app_started"),
        "the batch recorded before close reached the spool: {events:?}"
    );
}
