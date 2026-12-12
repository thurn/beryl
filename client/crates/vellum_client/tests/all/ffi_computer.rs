//! The library started through the C functions with `VELLUM_MODE_COMPUTER` and no data folder
//! runs the whole desktop app, as `app::run` does for the static binary: it uses the installed
//! app's folders for the profile `VELLUM_PROFILE` names, applies the settings saved there and
//! writes the ones the client asks to save, measures the GPU before the first frame for the
//! saved graphics setting, tells the client its platform, and records its build's commit in
//! the bug reports it writes.
//!
//! The installed app's folders are found from the environment (`HOME`, or `APPDATA` and
//! `LOCALAPPDATA` on Windows), and the commit is recorded once per process, so the app runs in
//! a child process of this test binary with an environment of its own.

use std::ffi::{CString, c_void};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use app_client::settings::{Graphics, RenderScale, Settings, WindowMode, WindowSize};
use kit_ui::input::KeyCode;
use vellum_client::ffi::{
    KEY_CODES, VELLUM_COMMAND, VELLUM_CONTROL, VELLUM_FOCUSED, VELLUM_KEY_DOWN, VELLUM_KEY_UP,
    VELLUM_MODE_COMPUTER, VELLUM_PAD_DISCONNECTED, VELLUM_STATUS_OK, VELLUM_UNFOCUSED,
    VellumClient, VellumConfig, VellumKey, VellumPadEvent, VellumRequest, VellumWindowSettings,
    render_dimensions, shows, vellum_client_close, vellum_client_frame, vellum_client_frame_window,
    vellum_client_frames_shown, vellum_client_fullscreen, vellum_client_handoff, vellum_client_key,
    vellum_client_lifecycle, vellum_client_new, vellum_client_new_with_language,
    vellum_client_next_request, vellum_client_offscreen, vellum_client_pad, vellum_client_status,
    vellum_client_text_insert, vellum_client_window_settings, vellum_client_window_size,
};
use vellum_client::frame_log::{self, InputLine};
use vellum_client::settings::{self, Unknown};

/// The profile the child's app runs as.
const PROFILE: &str = "ffi-computer";

#[test]
#[allow(unsafe_code)]
fn fullscreen_resolution_survives_resize_and_library_restart() {
    let data = tempfile::tempdir().expect("temporary app data");
    let saved = Settings {
        graphics: Graphics::Baseline,
        render_scale: RenderScale::Percent70,
        window_mode: WindowMode::Fullscreen,
        window_size: WindowSize::Custom(1330, 750),
        ..Settings::default()
    };
    settings::save(data.path(), saved, &Unknown::new()).expect("save the resolution");
    let path = CString::new(data.path().to_str().expect("UTF-8 path")).expect("no NUL");
    let (sender, _woke) = channel();
    let mut config = computer_config(&sender, std::ptr::null());
    config.data_dir = path.as_ptr();
    // SAFETY: the config and handoff bytes live through startup. Both clients are used
    // on their owning thread and the wake sender outlives them.
    unsafe {
        let app = vellum_client_new(&raw const config);
        assert!(!app.is_null());
        assert_eq!(vellum_client_offscreen(app, 1600, 900), VELLUM_STATUS_OK);
        // The desktop host times a swap's trial from the frames this count says were drawn.
        let shown = vellum_client_frames_shown(app);
        vellum_client_frame_window(app, 0, true);
        assert_eq!(vellum_client_frames_shown(app), shown + 1);
        assert_eq!(render_dimensions(app), Some(([1600, 900], [1120, 630])));
        assert_eq!(vellum_client_offscreen(app, 1440, 1000), VELLUM_STATUS_OK);
        vellum_client_frame_window(app, 20_000_000, true);
        assert_eq!(render_dimensions(app), Some(([1440, 1000], [1008, 700])));
        vellum_client_frame_window(app, 40_000_000, false);
        assert_eq!(render_dimensions(app), Some(([1440, 1000], [1440, 1000])));
        let mut window = VellumWindowSettings::default();
        assert_eq!(
            vellum_client_window_settings(app, &raw mut window),
            VELLUM_STATUS_OK
        );
        assert_eq!((window.width, window.height), (1330, 750));

        // A story cannot exercise the handoff bytes that the desktop host
        // transfers across a library restart. Enter setup on the fresh install.
        let mut clock = Clock {
            app,
            now: 40_000_000,
        };
        clock.until("the main menu opens", || shows(app, "Single Player"));
        clock.press(KeyCode::Enter, 0);
        clock.until("Single Player opens", || shows(app, "Advanced"));
        let length = vellum_client_handoff(app, std::ptr::null_mut(), 0);
        assert!(length > 0);
        let mut handoff = vec![0_u8; length as usize];
        assert_eq!(
            vellum_client_handoff(app, handoff.as_mut_ptr().cast(), length),
            length
        );
        vellum_client_close(app);

        config.handoff = handoff.as_ptr();
        config.handoff_len = length;
        config.wake_generation += 1;
        let app = vellum_client_new(&raw const config);
        assert!(!app.is_null());
        assert_eq!(vellum_client_offscreen(app, 1440, 1000), VELLUM_STATUS_OK);
        vellum_client_frame_window(app, 60_000_000, true);
        assert_eq!(render_dimensions(app), Some(([1440, 1000], [1008, 700])));
        let mut clock = Clock {
            app,
            now: 60_000_000,
        };
        clock.until("Single Player reopens", || shows(app, "Advanced"));
        clock.press(KeyCode::Escape, 0);
        clock.until("Back returns to the main menu", || {
            shows(app, "Multiplayer")
        });
        vellum_client_close(app);
    }
}

#[test]
fn a_computer_host_runs_the_whole_computer_app_through_the_c_functions() {
    let home = tempfile::tempdir().expect("a temporary home folder");
    let version_dir = home.path().join("version");
    std::fs::create_dir_all(&version_dir).expect("the version folder is made");
    let store = vellum_test_files::read("data/card-store.tsv").expect("the card store reads");
    std::fs::write(version_dir.join("card-store.tsv"), store).expect("the card store writes");
    // The harness names a test by its module path without the crate's name.
    let module = module_path!().split_once("::").map_or("", |(_, path)| path);
    let name = format!("{module}::computer_app_in_a_child_process");
    let output = Command::new(std::env::current_exe().expect("the test binary"))
        .args([name.as_str(), "--exact", "--ignored", "--nocapture"])
        .env("HOME", home.path())
        .env("APPDATA", home.path().join("roaming"))
        .env("LOCALAPPDATA", home.path().join("local"))
        .env("VELLUM_PROFILE", PROFILE)
        .env("VELLUM_CACHE", home.path().join("cache"))
        .env("VELLUM_TEST_VERSION_DIR", &version_dir)
        .env_remove("VELLUM_BUGS")
        // Under cargo a bug report asks git for the commit; an installed app has no checkout,
        // so the child runs as one and its report must hold the build's commit.
        .env_remove("CARGO_MANIFEST_DIR")
        .output()
        .expect("the child runs");
    assert!(
        output.status.success(),
        "the child failed.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // A filter that matched no test would succeed too.
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the child ran its test: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn a_computer_host_returns_null_when_version_dir_has_no_card_store() {
    let home = tempfile::tempdir().expect("a temporary home folder");
    let version_dir = home.path().join("empty-version");
    std::fs::create_dir_all(&version_dir).expect("the empty version folder is made");
    let module = module_path!().split_once("::").map_or("", |(_, path)| path);
    let name = format!("{module}::computer_app_missing_card_store_in_a_child_process");
    let output = Command::new(std::env::current_exe().expect("the test binary"))
        .args([name.as_str(), "--exact", "--ignored", "--nocapture"])
        .env("HOME", home.path())
        .env("APPDATA", home.path().join("roaming"))
        .env("LOCALAPPDATA", home.path().join("local"))
        .env("VELLUM_PROFILE", PROFILE)
        .env("VELLUM_CACHE", home.path().join("cache"))
        .env("VELLUM_TEST_VERSION_DIR", &version_dir)
        .env_remove("VELLUM_BUGS")
        .env_remove("CARGO_MANIFEST_DIR")
        .output()
        .expect("the child runs");
    assert!(
        output.status.success(),
        "the child failed.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("card-store.tsv"),
        "expected error mentioning card-store.tsv on stderr, got:\n{stderr}"
    );
}

/// Run only by the test above, in an environment whose home folder is temporary.
#[test]
#[ignore = "run in a child process with a temporary home folder"]
#[allow(unsafe_code)]
fn computer_app_missing_card_store_in_a_child_process() {
    assert!(
        std::env::var_os("VELLUM_PROFILE").is_some_and(|profile| profile == PROFILE),
        "run only by its parent test"
    );
    let version_dir =
        CString::new(std::env::var("VELLUM_TEST_VERSION_DIR").expect("the version folder is set"))
            .expect("the path has no NUL byte");
    let (sender, _woke) = channel::<u64>();
    let config = computer_config(&sender, version_dir.as_ptr());
    // SAFETY: the config is whole and `version_dir` lives for the call.
    let app = unsafe { vellum_client_new(&raw const config) };
    assert!(
        app.is_null(),
        "vellum_client_new returns NULL when version_dir has no card-store.tsv"
    );
}

/// Run only by the test above, in an environment whose home folder is temporary.
#[test]
#[ignore = "run in a child process with a temporary home folder"]
#[allow(unsafe_code)]
fn computer_app_in_a_child_process() {
    assert!(
        std::env::var_os("VELLUM_PROFILE").is_some_and(|profile| profile == PROFILE),
        "run only by its parent test"
    );
    let dirs = vellum_shell::Dirs::for_installed_app(vellum_shell::Profile::current())
        .expect("the environment names a home folder");
    std::fs::create_dir_all(&dirs.data).expect("the data folder is made");
    let saved = Settings {
        graphics: Graphics::Baseline,
        window_mode: WindowMode::Windowed,
        window_size: WindowSize::Hd900,
        ..Settings::default()
    };
    settings::save(&dirs.data, saved, &Unknown::new()).expect("the settings save");
    let version_dir =
        CString::new(std::env::var("VELLUM_TEST_VERSION_DIR").expect("the version folder is set"))
            .expect("the path has no NUL byte");
    let (sender, woke) = channel::<u64>();
    let config = computer_config(&sender, version_dir.as_ptr());
    // SAFETY: the config is whole, `version_dir` lives for the call, and the callback's sender
    // outlives the app, which is closed below.
    let app = unsafe { vellum_client_new_with_language(&raw const config, c"en-US".as_ptr()) };
    assert!(
        !app.is_null(),
        "the app starts with version_dir/card-store.tsv"
    );
    check_initial_window_settings(app);
    // Only a hang reaches this limit: the session's first view comes within a second.
    woke.recv_timeout(Duration::from_secs(120))
        .expect("the start screen's first view wakes the host");
    let mut clock = Clock { app, now: 0 };
    // SAFETY: `app` came from `vellum_client_new` and is used on this thread only.
    unsafe {
        assert_eq!(vellum_client_offscreen(app, 1600, 900), VELLUM_STATUS_OK);
    }
    clock.frames(2);

    clock.check_host_inputs(&dirs.data);

    // Cmd+B opens the bug report, Return takes the whole window, and Cmd+Return saves the
    // description typed. `Cmd` is the Command key only on a Mac, so the save is pressed with
    // the platform's key, which the client knows only from the platform input.
    let command = if cfg!(target_os = "macos") {
        VELLUM_COMMAND
    } else {
        VELLUM_CONTROL
    };
    clock.press(KeyCode::B, command);
    clock.frames(4);
    clock.press(KeyCode::Enter, 0);
    clock.frames(4);
    // SAFETY: as above, and the text lives for the call.
    unsafe {
        assert_eq!(
            vellum_client_text_insert(app, c"Computer mode report".as_ptr()),
            VELLUM_STATUS_OK
        );
    }
    clock.frames(1);
    clock.press(KeyCode::Enter, command);
    clock.until("the bug report is saved", || {
        saved_report(&dirs.bugs).is_some()
    });
    let report = saved_report(&dirs.bugs).expect("the report was found");
    // SAFETY: as above; the app is not used after it is closed.
    unsafe {
        assert_eq!(vellum_client_status(app), VELLUM_STATUS_OK);
        vellum_client_close(app);
    }

    let commit = env!("VELLUM_COMMIT");
    let commit = commit.strip_suffix("-dirty").unwrap_or(commit);
    assert!(
        report.lines().any(|line| line
            .strip_prefix("commit: ")
            .is_some_and(|line| line.starts_with(commit))),
        "the report records the build's commit {commit}:\n{report}"
    );

    let frames = PathBuf::from(std::env::var_os("VELLUM_CACHE").expect("the cache is set"))
        .join("b3d")
        .join("frames");
    let log = only_log(&frames);
    for event in ["Focused(false)", "Focused(true)"] {
        assert!(log.inputs.contains(&InputLine::Lifecycle {
            event: event.to_owned()
        }));
    }
    assert!(
        log.inputs
            .contains(&InputLine::PadConnection { connected: false })
    );
    let tier = log.tier.expect("the log records how the tier was chosen");
    assert_eq!(
        tier.setting, "baseline",
        "the saved graphics setting chose the tier"
    );
    assert_eq!(tier.tier, "baseline");
    assert!(
        log.inputs.contains(&InputLine::Platform {
            mac: cfg!(target_os = "macos")
        }),
        "the platform input was sent: {:?}",
        log.inputs
    );
}

#[allow(unsafe_code)]
fn check_initial_window_settings(app: *mut VellumClient) {
    let mut preferences = VellumWindowSettings::default();
    // SAFETY: the caller created the live client on this thread and preferences is writable.
    let status = unsafe { vellum_client_window_settings(app, &raw mut preferences) };
    assert_eq!(status, VELLUM_STATUS_OK);
    assert_eq!(
        preferences,
        VellumWindowSettings {
            width: 1600,
            height: 900,
            fullscreen: false,
        }
    );
}

/// A config that starts a live game as a computer's host, with no data folder, whose wake
/// callback sends on `sender`.
fn computer_config(sender: &Sender<u64>, version_dir: *const std::ffi::c_char) -> VellumConfig {
    VellumConfig {
        size: u32::try_from(size_of::<VellumConfig>()).expect("the config is small"),
        fixture: std::ptr::null(),
        data_dir: std::ptr::null(),
        stand_in: std::ptr::null(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: std::ptr::null(),
        stand_in_seed: 0,
        display_hz: 60.0,
        wake: Some(woken),
        context: std::ptr::from_ref(sender).cast_mut().cast(),
        mode: VELLUM_MODE_COMPUTER,
        version_dir,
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

/// The app's clock, which the test moves on a frame at a time.
struct Clock {
    app: *mut VellumClient,
    now: u64,
}

impl Clock {
    /// Delivers focus and controller events for the frame log, then checks that window input
    /// saves the player's resize and fullscreen setting.
    #[allow(unsafe_code)]
    fn check_host_inputs(&mut self, data: &Path) {
        let app = self.app;
        // SAFETY: the client is live on this thread.
        unsafe {
            for event in [VELLUM_UNFOCUSED, VELLUM_FOCUSED] {
                assert_eq!(vellum_client_lifecycle(app, event), VELLUM_STATUS_OK);
            }
            assert_eq!(
                vellum_client_pad(
                    app,
                    VellumPadEvent {
                        kind: VELLUM_PAD_DISCONNECTED,
                        ..VellumPadEvent::default()
                    },
                ),
                VELLUM_STATUS_OK
            );
            assert_eq!(vellum_client_window_size(app, 1330, 750), VELLUM_STATUS_OK);
            assert_eq!(vellum_client_fullscreen(app, true), VELLUM_STATUS_OK);
        }
        self.until("the changed settings are written", || {
            settings::load(data).settings.is_some_and(|settings| {
                settings.window_mode == WindowMode::Fullscreen
                    && settings.window_size == WindowSize::Custom(1330, 750)
            })
        });
        let changed = settings::load(data)
            .settings
            .expect("the changed settings read");
        assert_eq!(changed.graphics, Graphics::Baseline);
    }

    /// Asks the app for `count` frames, a 60 Hz tick apart.
    #[allow(unsafe_code)]
    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.now += 16_666_667;
            // SAFETY: the app is open and used on this thread only.
            unsafe { vellum_client_frame(self.app, self.now) };
            // A host takes every request after each frame: the app carries out its own ones,
            // such as saving the settings, as they are taken.
            let mut request = VellumRequest {
                kind: 0,
                haptic: 0,
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
                text: std::ptr::null(),
            };
            // SAFETY: as above, and `request` is writable.
            while unsafe { vellum_client_next_request(self.app, &raw mut request) } {}
        }
    }

    /// Asks for frames until `done`, waiting a little between them, for what another thread
    /// writes. Only a hang reaches the limit.
    fn until(&mut self, what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..1200 {
            if done() {
                return;
            }
            self.frames(1);
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("timed out waiting until {what}");
    }

    /// Presses and releases `code` with the modifier bits `modifiers`, then draws a frame.
    #[allow(unsafe_code)]
    fn press(&mut self, code: KeyCode, modifiers: u32) {
        let index = KEY_CODES.iter().position(|each| *each == code);
        let code = u32::try_from(index.expect("the header names the key")).expect("few keys");
        for phase in [VELLUM_KEY_DOWN, VELLUM_KEY_UP] {
            let key = VellumKey {
                code,
                phase,
                modifiers,
            };
            // SAFETY: the app is open and used on this thread only.
            unsafe { vellum_client_key(self.app, key) };
            self.frames(1);
        }
    }
}

/// The text of the report saved in `bugs`, once there is one.
fn saved_report(bugs: &Path) -> Option<String> {
    std::fs::read_dir(bugs)
        .ok()?
        .flatten()
        .find_map(|entry| std::fs::read_to_string(entry.path().join("report.md")).ok())
}

/// The one frame log in `dir`.
fn only_log(dir: &Path) -> frame_log::Log {
    let logs: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("the frames folder reads")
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
    frame_log::read(log).expect("the frame log reads")
}

/// The wake callback: it sends on the channel its context points to.
#[allow(unsafe_code)]
unsafe extern "C" fn woken(context: *mut c_void, generation: u64) {
    // SAFETY: the context is the test's sender, alive until the app is closed.
    let sender = unsafe { &*context.cast::<Sender<u64>>() };
    let _ = sender.send(generation);
}
