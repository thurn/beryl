//! The C functions as a host calls them. `tests/c/header.c` calls every function of
//! `include/vellum_client.h` with the header's own types and constants, and the frame log the app
//! wrote shows which of its inputs arrived: each valid one, and neither invalid one. An app
//! started with no recording plays a live game, whose first view wakes the host, and whose frame
//! log is summarized when the app is suspended, since a phone's app never exits by itself.

use std::ffi::{CString, c_char, c_void};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use kit_ui::input::KeyCode;
use vellum_client::ffi::{
    KEY_CODES, VELLUM_BUTTON_BACK, VELLUM_BUTTON_FORWARD, VELLUM_BUTTON_NONE,
    VELLUM_CURSOR_DEFAULT, VELLUM_CURSOR_GRAB, VELLUM_CURSOR_GRABBING, VELLUM_CURSOR_HIDDEN,
    VELLUM_CURSOR_NOT_ALLOWED, VELLUM_CURSOR_POINTER, VELLUM_CURSOR_TEXT, VELLUM_INTERFACE_MAJOR,
    VELLUM_INTERFACE_MINOR, VELLUM_KEY_DOWN, VELLUM_KEY_UP, VELLUM_MODE_COMPUTER,
    VELLUM_MODE_MOBILE, VELLUM_PHASE_MAGNIFY, VELLUM_PHASE_ROTATE, VELLUM_PHASE_WHEEL,
    VELLUM_POINTER_MOUSE, VELLUM_REQUEST_ATTENTION, VELLUM_REQUEST_BEGIN_TEXT_ENTRY,
    VELLUM_REQUEST_SET_CURSOR, VELLUM_REQUEST_SET_TITLE, VELLUM_STATUS_FAILED, VELLUM_STATUS_OK,
    VELLUM_SUSPENDED, VELLUM_WAKE_NEVER, VELLUM_WHEEL_LINES, VellumClient, VellumConfig, VellumKey,
    VellumKeyCode, VellumPointer, VellumRequest, field, panic_on_next_call, reduced_motion, shows,
    vellum_client_close, vellum_client_file_dropped, vellum_client_frame, vellum_client_handoff,
    vellum_client_key, vellum_client_key_code, vellum_client_lifecycle, vellum_client_new,
    vellum_client_next_request, vellum_client_offscreen, vellum_client_paste,
    vellum_client_pointer_wheel, vellum_client_reduce_motion, vellum_client_status,
    vellum_client_text_insert, vellum_client_text_preedit, vellum_interface_version,
};
use vellum_client::fixture;
use vellum_client::frame_log::{self, InputLine};

#[allow(unsafe_code)]
#[link(name = "vellum_client_header_test", kind = "static")]
unsafe extern "C" {
    /// Defined in `tests/c/header.c`: 0 when every call returned what the header says.
    fn vellum_client_header_test(data_dir: *const c_char, short_dir: *const c_char) -> i32;
}

/// A folder of this test's own, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vellum-client-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder is made");
    dir
}

#[test]
#[allow(unsafe_code)]
fn the_header_test_calls_every_function_and_its_valid_inputs_arrive() {
    let dir = folder("ffi-header");
    let short_dir = folder("ffi-header-short");
    for dir in [&dir, &short_dir] {
        fixture::write("verbs-zones", &dir.join("verbs-zones.json")).expect("the recording writes");
    }
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let short_path =
        CString::new(short_dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    // SAFETY: the C program takes NUL-terminated paths that live for the call.
    let failed = unsafe { vellum_client_header_test(path.as_ptr(), short_path.as_ptr()) };
    assert_eq!(failed, 0, "check {failed} of tests/c/header.c failed");

    let logs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("the folder reads")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .collect();
    let [log] = logs.as_slice() else {
        panic!(
            "expected one frame log in {}, found {logs:?}",
            dir.display()
        );
    };
    let log_path = log;
    let log = frame_log::read(log).expect("the frame log reads");
    assert!(
        (log.run.display_hz - 120.0).abs() < 1e-3,
        "the log counts frames against the display rate the host gave, not {}",
        log.run.display_hz
    );
    let pointers: Vec<(u8, &str, f32)> = log
        .inputs
        .iter()
        .filter_map(|line| match line {
            InputLine::Pointer {
                id, phase, wheel_y, ..
            } => Some((*id, phase.as_str(), *wheel_y)),
            _ => None,
        })
        .collect();
    let notch = wheel_notch_points();
    assert_eq!(
        pointers,
        [
            (1, "Down", 0.0),
            (1, "Move", 0.0),
            (1, "Up", 0.0),
            (0, "Wheel", 3.0),
            (0, "Wheel", 2.0 * notch),
        ],
        "a wheel in pixels arrives as sent, and one in lines scaled by the data's notch"
    );
    let keys: Vec<(&str, &str)> = log
        .inputs
        .iter()
        .filter_map(|line| match line {
            InputLine::Key { code, phase, .. } => Some((code.as_str(), phase.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(keys, [("Back", "Down"), ("Back", "Up")]);
    let stamps = key_stamps(log_path);
    let [(at, Some(os)), (_, None)] = stamps.as_slice() else {
        panic!(
            "the key going down carries the system's stamp and the one going up none: {stamps:?}"
        );
    };
    assert!(at - os >= 19.9, "taken at {at} ms, stamped at {os} ms");
    let others: Vec<&InputLine> = log
        .inputs
        .iter()
        .filter(|line| !matches!(line, InputLine::Pointer { .. } | InputLine::Key { .. }))
        .collect();
    assert_eq!(
        others,
        [
            &InputLine::Surface {
                width: 800.0,
                height: 600.0,
                scale: 1.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            },
            &InputLine::Text { length: 5 },
            &InputLine::Text { length: 2 },
            &InputLine::Text { length: 0 },
            &InputLine::Lifecycle {
                event: "LowMemory".to_owned()
            },
        ]
    );
    assert!(log.summary.is_some(), "closing the app finishes its log");
}

/// The points one line of a wheel scrolls, from the checkout's pointer data.
fn wheel_notch_points() -> f32 {
    let text = vellum_test_files::read_to_string("data/client/pointer.json")
        .expect("the pointer data reads");
    let data: serde_json::Value = serde_json::from_str(&text).expect("the pointer data parses");
    data["wheel_notch_points"]
        .as_f64()
        .expect("the pointer data has a notch") as f32
}

/// The `VELLUM_INTERFACE_` define named `name` in the header's text.
fn header_define(header: &str, name: &str) -> u32 {
    let prefix = format!("#define {name} ");
    header
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("the header defines {name}"))
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("{name} is a number"))
}

#[test]
fn the_header_names_the_interface_version_the_library_has() {
    let header =
        vellum_test_files::read_to_string("client/crates/vellum_client/include/vellum_client.h")
            .expect("the header reads");
    let major = header_define(&header, "VELLUM_INTERFACE_MAJOR");
    let minor = header_define(&header, "VELLUM_INTERFACE_MINOR");
    assert_eq!(
        (major, minor),
        (VELLUM_INTERFACE_MAJOR, VELLUM_INTERFACE_MINOR)
    );
    assert_eq!(vellum_interface_version(), (major << 16) | minor);
}

/// The value of the enumerator `name` in the header's text.
fn header_constant(header: &str, name: &str) -> u32 {
    let prefix = format!("{name} = ");
    header
        .lines()
        .find_map(|line| line.trim_start().strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("the header names {name}"))
        .trim_end_matches(',')
        .parse()
        .unwrap_or_else(|_| panic!("{name} is a number"))
}

#[test]
fn the_minor_7_constants_are_the_headers() {
    let header =
        vellum_test_files::read_to_string("client/crates/vellum_client/include/vellum_client.h")
            .expect("the header reads");
    let ours = [
        ("VELLUM_PHASE_MAGNIFY", VELLUM_PHASE_MAGNIFY),
        ("VELLUM_PHASE_ROTATE", VELLUM_PHASE_ROTATE),
        ("VELLUM_BUTTON_BACK", VELLUM_BUTTON_BACK),
        ("VELLUM_BUTTON_FORWARD", VELLUM_BUTTON_FORWARD),
        ("VELLUM_REQUEST_SET_CURSOR", VELLUM_REQUEST_SET_CURSOR),
        ("VELLUM_REQUEST_ATTENTION", VELLUM_REQUEST_ATTENTION),
        ("VELLUM_REQUEST_SET_TITLE", VELLUM_REQUEST_SET_TITLE),
        ("VELLUM_CURSOR_DEFAULT", VELLUM_CURSOR_DEFAULT),
        ("VELLUM_CURSOR_POINTER", VELLUM_CURSOR_POINTER),
        ("VELLUM_CURSOR_TEXT", VELLUM_CURSOR_TEXT),
        ("VELLUM_CURSOR_GRAB", VELLUM_CURSOR_GRAB),
        ("VELLUM_CURSOR_GRABBING", VELLUM_CURSOR_GRABBING),
        ("VELLUM_CURSOR_NOT_ALLOWED", VELLUM_CURSOR_NOT_ALLOWED),
        ("VELLUM_CURSOR_HIDDEN", VELLUM_CURSOR_HIDDEN),
    ];
    for (name, value) in ours {
        assert_eq!(header_constant(&header, name), value, "{name}");
    }
    assert_eq!(size_of::<VellumKeyCode>(), 12, "three uint32_t fields");
}

#[test]
#[allow(unsafe_code)]
fn a_running_client_accepts_key_codes_and_dropped_files_and_a_failed_one_does_not() {
    let dir = folder("ffi-minor-7");
    fixture::write("verbs-zones", &dir.join("verbs-zones.json")).expect("the recording writes");
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let config = replay_config(&path);
    let semicolon = VellumKeyCode {
        usage: 0x33,
        phase: VELLUM_KEY_DOWN,
        modifiers: 0,
    };
    // SAFETY: the config's strings live for the call; the app stays on this thread and is closed.
    unsafe {
        let app = vellum_client_new(&raw const config);
        assert!(!app.is_null());
        assert_eq!(vellum_client_offscreen(app, 800, 600), VELLUM_STATUS_OK);
        assert_eq!(vellum_client_key_code(app, semicolon), VELLUM_STATUS_OK);
        assert_eq!(
            vellum_client_file_dropped(app, c"deck.txt".as_ptr(), 10.0, 20.0),
            VELLUM_STATUS_OK
        );
        panic_on_next_call(app);
        assert_eq!(vellum_client_offscreen(app, 800, 600), VELLUM_STATUS_FAILED);
        assert_eq!(vellum_client_key_code(app, semicolon), VELLUM_STATUS_FAILED);
        assert_eq!(
            vellum_client_file_dropped(app, c"deck.txt".as_ptr(), 10.0, 20.0),
            VELLUM_STATUS_FAILED
        );
        vellum_client_close(app);
    }
}

/// The `at_ms` and `os_ms` of each key line in the frame log at `path`: when the client took the
/// key, and when the system stamped it where the host said (`vellum_client_input_age`).
fn key_stamps(path: &std::path::Path) -> Vec<(f64, Option<f64>)> {
    let text = std::fs::read_to_string(path).expect("the frame log reads");
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|line| line.get("input").cloned())
        .filter(|input| input.get("key").is_some())
        .map(|input| {
            let at = input["at_ms"].as_f64().expect("an input has its time");
            (at, input.get("os_ms").and_then(serde_json::Value::as_f64))
        })
        .collect()
}

/// A config replaying the recording `verbs-zones` from `data_dir`.
fn replay_config(data_dir: &CString) -> VellumConfig {
    VellumConfig {
        size: u32::try_from(size_of::<VellumConfig>()).expect("the config is small"),
        fixture: c"verbs-zones".as_ptr(),
        data_dir: data_dir.as_ptr(),
        stand_in: std::ptr::null(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: std::ptr::null(),
        stand_in_seed: 0,
        display_hz: 120.0,
        wake: None,
        context: std::ptr::null_mut(),
        mode: VELLUM_MODE_MOBILE,
        version_dir: std::ptr::null(),
        handoff: std::ptr::null(),
        handoff_len: 0,
        wake_generation: 0,
        channel: std::ptr::null(),
        host_commit: std::ptr::null(),
        host_interface: 0,
        launch_wait_ms: 0,
        host_ms: 0,
    }
}

#[test]
#[allow(unsafe_code)]
fn system_reduce_motion_reaches_the_frame_through_c() {
    let dir = folder("ffi-reduce-motion");
    fixture::write("verbs-zones", &dir.join("verbs-zones.json")).expect("the recording writes");
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let config = replay_config(&path);
    // SAFETY: the config's strings live for the call; the app stays on this thread and is closed.
    unsafe {
        let app = vellum_client_new(&raw const config);
        assert!(!app.is_null());
        assert_eq!(vellum_client_reduce_motion(app, true), VELLUM_STATUS_OK);
        assert_eq!(vellum_client_offscreen(app, 800, 600), VELLUM_STATUS_OK);
        vellum_client_frame(app, 1_000_000_000);
        assert!(reduced_motion(app));
        assert_eq!(vellum_client_reduce_motion(app, false), VELLUM_STATUS_OK);
        vellum_client_frame(app, 1_016_666_667);
        assert!(!reduced_motion(app));
        vellum_client_close(app);
    }
}

#[test]
#[allow(unsafe_code)]
fn a_panic_in_a_call_fails_the_client_instead_of_reaching_the_host() {
    let dir = folder("ffi-panic");
    fixture::write("verbs-zones", &dir.join("verbs-zones.json")).expect("the recording writes");
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let config = replay_config(&path);
    // SAFETY: the config's strings live for the call.
    let app = unsafe { vellum_client_new(&raw const config) };
    assert!(!app.is_null(), "the app starts");
    // SAFETY: `app` came from `vellum_client_new` and is used on this thread only.
    unsafe {
        assert_eq!(vellum_client_status(app), VELLUM_STATUS_OK);
        panic_on_next_call(app);
        assert_eq!(
            vellum_client_offscreen(app, 800, 600),
            VELLUM_STATUS_FAILED,
            "the call that panicked fails"
        );
        assert_eq!(vellum_client_status(app), VELLUM_STATUS_FAILED);
        assert_eq!(
            vellum_client_offscreen(app, 800, 600),
            VELLUM_STATUS_FAILED,
            "every later call fails without running"
        );
        let wake = vellum_client_frame(app, 1_000_000_000);
        assert_eq!(
            wake.kind, VELLUM_WAKE_NEVER,
            "a failed client wants no frame"
        );
        assert_eq!(
            wake.hz.to_bits(),
            0.0_f32.to_bits(),
            "a failed client requests no frame rate"
        );
        assert_eq!(
            vellum_client_handoff(app, std::ptr::null_mut(), 0),
            0,
            "a failed client hands off nothing"
        );
        assert_eq!(
            vellum_client_reduce_motion(app, true),
            VELLUM_STATUS_FAILED,
            "a failed client rejects reduce-motion updates"
        );
        assert_eq!(
            vellum_client_lifecycle(app, VELLUM_SUSPENDED),
            VELLUM_STATUS_FAILED,
            "a failed client rejects lifecycle events"
        );
        assert!(
            request_kinds(app).is_empty(),
            "a failed client emits no requests"
        );
        vellum_client_close(app);
    }
}

/// What `app`'s `vellum_client_handoff` gives, read as JSON, after checking that a call with no
/// buffer gives the same length and writes nothing.
///
/// # Safety
///
/// `app` must come from `vellum_client_new` and be used on this thread only.
#[allow(unsafe_code)]
unsafe fn handoff_of(app: *mut VellumClient) -> Vec<u8> {
    // SAFETY: the caller's promise; no buffer is passed, so nothing is written.
    let length = unsafe { vellum_client_handoff(app, std::ptr::null_mut(), 0) };
    let mut bytes = vec![0_u8; length as usize];
    // SAFETY: as above, with a buffer of `length` writable bytes.
    let written = unsafe { vellum_client_handoff(app, bytes.as_mut_ptr().cast(), length) };
    assert_eq!(written, length, "the length is the same with a buffer");
    assert!(!bytes.contains(&0), "the handoff has no NUL");
    bytes
}

#[test]
#[allow(unsafe_code)]
fn a_second_client_started_with_the_first_ones_handoff_hands_off_the_same_form() {
    let dir = folder("ffi-handoff");
    fixture::write("verbs-zones", &dir.join("verbs-zones.json")).expect("the recording writes");
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    // A handoff from some later version, with a field this one does not know.
    let given = serde_json::json!({
        "start": {"deck": "forgetful-fish", "effort": 40, "fair": false, "seed": "1234"},
        "from_a_later_version": {"anything": [1, 2, 3]},
    })
    .to_string();
    let mut config = replay_config(&path);
    config.handoff = given.as_ptr();
    config.handoff_len = u32::try_from(given.len()).expect("the handoff is small");
    // SAFETY: the config's strings and handoff live for the call.
    let first = unsafe { vellum_client_new(&raw const config) };
    assert!(!first.is_null(), "the first app starts");
    // SAFETY: `first` came from `vellum_client_new` and is used on this thread only.
    let handed = unsafe { handoff_of(first) };
    let read: serde_json::Value = serde_json::from_slice(&handed).expect("the handoff is JSON");
    assert_eq!(
        read["start"],
        // The given form had no opponent deck, format or opponent count, so the handoff names
        // the defaults: a "random" opponent deck, a game that is not Commander, three Commander
        // opponents and the first Commander deck.
        serde_json::json!({"deck": "forgetful-fish", "effort": 40, "fair": false, "seed": "1234", "opponentDeck": "random", "commanderGame": false, "opponents": 3, "commander": "commander-adeline"}),
        "the first app took the given form over"
    );
    assert_eq!(read["tier"], "baseline", "the feed's tier is added");
    config.handoff = handed.as_ptr();
    config.handoff_len = u32::try_from(handed.len()).expect("the handoff is small");
    // SAFETY: as above.
    let second = unsafe { vellum_client_new(&raw const config) };
    assert!(!second.is_null(), "the second app starts");
    // SAFETY: both came from `vellum_client_new` and are used on this thread only.
    unsafe {
        assert_eq!(
            handoff_of(second),
            handed,
            "the second app hands off the same"
        );
        vellum_client_close(first);
        vellum_client_close(second);
    }
}

/// The wake callback the live test gives: it sends on the channel its context points to.
#[allow(unsafe_code)]
unsafe extern "C" fn woken(context: *mut c_void, generation: u64) {
    // SAFETY: the context is the test's sender, alive until the app is closed.
    let sender = unsafe { &*context.cast::<Sender<u64>>() };
    let _ = sender.send(generation);
}

#[test]
#[allow(unsafe_code)]
fn with_no_recording_the_app_plays_a_live_game_whose_views_wake_the_host() {
    // A live app sets the process's write failure hook.
    let _hook = super::write_failures::hook_lock();
    let dir = folder("ffi-live");
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let (sender, woke) = channel::<u64>();
    let config = VellumConfig {
        fixture: std::ptr::null(),
        wake: Some(woken),
        context: std::ptr::from_ref(&sender).cast_mut().cast(),
        wake_generation: 7,
        ..replay_config(&path)
    };
    // SAFETY: the config's strings live for the call, and the callback's sender outlives the
    // app, which is closed below.
    let app = unsafe { vellum_client_new(&raw const config) };
    assert!(!app.is_null(), "the app starts with no recording");
    // Only a hang reaches this limit: the session's first view comes within a second.
    let woken = woke.recv_timeout(Duration::from_secs(120));
    // SAFETY: `app` came from `vellum_client_new` and is used on this thread only.
    unsafe {
        vellum_client_offscreen(app, 800, 600);
        vellum_client_frame(app, 1_000_000_000);
        vellum_client_lifecycle(app, VELLUM_SUSPENDED);
    }
    // The log's own thread writes the summary; only a hang reaches this limit.
    let summarized = (0..1200).any(|_| {
        let found = logged_summary(&dir);
        if !found {
            std::thread::sleep(Duration::from_millis(100));
        }
        found
    });
    // SAFETY: the app came from `vellum_client_new` and is not used again.
    unsafe { vellum_client_close(app) };
    let left = left_running();
    assert!(
        left.is_empty(),
        "threads the app started were still running after close: {left:?}"
    );
    assert_eq!(
        woken.ok(),
        Some(7),
        "a view of the live game wakes the host with the generation it gave"
    );
    assert!(
        summarized,
        "suspending a live game wrote no summary before the app closed"
    );
}

/// The threads still running whose owners join them when the client closes: the asset
/// workers and the late-scan thread, the glyph worker, the art download thread, the GPU timer,
/// the audio thread and its decoders, the settings writer and the frame log's writer. The
/// session's and games' threads are left out until their owners join them too.
///
/// The registry is the process's. The tests run under nextest, which gives each test a process
/// of its own, so the threads listed are this test's.
fn left_running() -> Vec<String> {
    const JOINED: [&str; 10] = [
        "vellum-assets-",
        "vellum-assets-late",
        "vellum-glyphs",
        "vellum-art",
        "scene GPU timing",
        "audio",
        "sound decoder",
        "music decoder",
        "settings writer",
        "frame log",
    ];
    vellum_host::registry::running()
        .into_iter()
        .filter(|name| JOINED.iter().any(|joined| name.starts_with(joined)))
        .collect()
}

/// Whether a frame log in `dir` holds a summary line yet.
fn logged_summary(dir: &std::path::Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry.path().extension().is_some_and(|e| e == "jsonl")
                && frame_log::read(&entry.path()).is_ok_and(|log| log.summary.is_some())
        })
    })
}

/// The header's `VELLUM_KEY_` value for `code`: its index in `KEY_CODES`.
pub(super) fn key_value(code: KeyCode) -> u32 {
    let index = KEY_CODES.iter().position(|each| *each == code);
    u32::try_from(index.expect("the header names the key")).expect("few keys")
}

/// Presses and releases `code` with no modifier.
///
/// # Safety
///
/// `app` must come from `vellum_client_new` and not be closed.
#[allow(unsafe_code)]
pub(super) unsafe fn press(app: *mut VellumClient, code: u32) {
    for phase in [VELLUM_KEY_DOWN, VELLUM_KEY_UP] {
        let key = VellumKey {
            code,
            phase,
            modifiers: 0,
        };
        // SAFETY: the caller's promise.
        unsafe { vellum_client_key(app, key) };
    }
}

/// The kinds of every request the app has made since the last call.
///
/// # Safety
///
/// `app` must come from `vellum_client_new` and not be closed.
#[allow(unsafe_code)]
unsafe fn request_kinds(app: *mut VellumClient) -> Vec<u32> {
    let mut kinds = Vec::new();
    let mut out = VellumRequest {
        kind: 0,
        haptic: 0,
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        text: std::ptr::null(),
    };
    // SAFETY: the caller's promise, and `out` is a writable request.
    while unsafe { vellum_client_next_request(app, &raw mut out) } {
        kinds.push(out.kind);
    }
    kinds
}

/// The start screen's seed field's text, as the app holds it.
///
/// # Safety
///
/// `app` must come from `vellum_client_new` and not be closed.
#[allow(unsafe_code)]
unsafe fn seed(app: *mut VellumClient) -> String {
    // SAFETY: the caller's promise.
    unsafe { field(app, "seed") }
        .expect("the app has not failed")
        .text
}

#[test]
#[allow(unsafe_code)]
fn a_computer_host_types_composes_and_pastes_into_the_start_screens_seed_field() {
    // An older library handed off a flat form with its seed editor focused.
    // Only a live host can verify that the restored field requests text input.
    let _hook = super::write_failures::hook_lock();
    let legacy = br#"{"screen":"start","start":{"seed":""},"focus":"seed"}"#;
    let dir = tempfile::tempdir().expect("a temporary home");
    let path = CString::new(dir.path().to_string_lossy().as_bytes()).expect("no NUL in the path");
    let (sender, woke) = channel::<u64>();
    let config = VellumConfig {
        fixture: std::ptr::null(),
        mode: VELLUM_MODE_COMPUTER,
        handoff: legacy.as_ptr(),
        handoff_len: u32::try_from(legacy.len()).unwrap(),
        wake: Some(woken),
        context: std::ptr::from_ref(&sender).cast_mut().cast(),
        ..replay_config(&path)
    };
    // SAFETY: the config's strings live for the call, and the callback's sender outlives the
    // app, which is closed below.
    let app = unsafe { vellum_client_new(&raw const config) };
    assert!(!app.is_null(), "the app starts with no recording");
    // Only a hang reaches this limit: the session's first view comes within a second.
    woke.recv_timeout(Duration::from_secs(120))
        .expect("the start screen's first view wakes the host");
    let mut now = 1_000_000_000;
    // SAFETY: `app` came from `vellum_client_new` and is used on this thread only, and each
    // string lives for its call.
    unsafe {
        assert_eq!(vellum_client_offscreen(app, 1600, 900), VELLUM_STATUS_OK);
        let mut frame = || {
            now += 16_666_667;
            vellum_client_frame(app, now);
        };
        frame();
        while !shows(app, "seed") {
            woke.recv_timeout(Duration::from_secs(120))
                .expect("the session wakes the host");
            frame();
        }
        assert!(request_kinds(app).contains(&VELLUM_REQUEST_BEGIN_TEXT_ENTRY));
        let restored: serde_json::Value = serde_json::from_slice(&handoff_of(app)).unwrap();
        assert_eq!(restored["menu"]["route"], "single-player");
        assert_eq!(restored["menu"]["control"], "seed");

        assert_eq!(
            vellum_client_text_insert(app, c"12".as_ptr()),
            VELLUM_STATUS_OK
        );
        frame();
        assert_eq!(seed(app), "12", "typed text is inserted at the caret");

        assert_eq!(
            vellum_client_text_preedit(app, c"3".as_ptr()),
            VELLUM_STATUS_OK
        );
        frame();
        assert_eq!(
            seed(app),
            "12",
            "composing text is not yet part of the field's text"
        );
        press(app, key_value(KeyCode::Backspace));
        frame();
        assert_eq!(
            seed(app),
            "12",
            "while an input method composes, its keys are its own"
        );
        assert_eq!(
            vellum_client_text_preedit(app, c"".as_ptr()),
            VELLUM_STATUS_OK
        );
        press(app, key_value(KeyCode::Backspace));
        frame();
        assert_eq!(
            seed(app),
            "1",
            "an empty preedit ends composing, so Backspace deletes again"
        );

        assert_eq!(vellum_client_paste(app, c"45".as_ptr()), VELLUM_STATUS_OK);
        frame();
        assert_eq!(seed(app), "145", "pasted text is inserted at the caret");

        let wheel = VellumPointer {
            kind: VELLUM_POINTER_MOUSE,
            phase: VELLUM_PHASE_WHEEL,
            x: 800.0,
            y: 450.0,
            button: VELLUM_BUTTON_NONE,
            wheel_y: 1.0,
            ..VellumPointer::default()
        };
        assert_eq!(
            vellum_client_pointer_wheel(app, wheel, VELLUM_WHEEL_LINES),
            VELLUM_STATUS_OK
        );
        frame();
        assert_eq!(
            seed(app),
            "145",
            "a wheel turn leaves the field's text alone"
        );
        assert_eq!(vellum_client_status(app), VELLUM_STATUS_OK);
        vellum_client_close(app);
    }
}
