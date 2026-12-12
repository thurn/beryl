//! A phone's settings, as its host drives them through the C functions: a setting the player
//! changes is in `settings.json` in the host's data folder once `vellum_client_close` returns,
//! and the next client started on that folder starts with it.
//!
//! The C functions cannot say where a control is, so each press goes where a headless client of
//! the same window size draws the control after the same presses.

use std::ffi::{CString, c_void};
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use super::ffi::{key_value, press};
use app_client::{Client, Config, Input};
use glam::Vec2;
use kit_frame::frame::{Frame, Role};
use kit_ui::input::{
    Button, Input as DeviceInput, Insets, Key, KeyCode, KeyPhase, Modifiers, Pointer, PointerKind,
    PointerPhase, Size,
};
use vellum_client::ffi::{
    VELLUM_BUTTON_PRIMARY, VELLUM_MODE_MOBILE, VELLUM_PHASE_DOWN, VELLUM_PHASE_UP,
    VELLUM_POINTER_MOUSE, VellumClient, VellumConfig, VellumPointer, VellumRequest, shows,
    vellum_client_close, vellum_client_frame, vellum_client_new, vellum_client_next_request,
    vellum_client_offscreen, vellum_client_pointer,
};

/// The phone window both clients draw in, in points at a scale of 1, as
/// `vellum_client_offscreen` gives it.
const WIDTH: u32 = 390;
const HEIGHT: u32 = 844;
/// A second, in the nanoseconds a frame's clock counts: long enough for the sheet to settle
/// after each press.
const SECOND: u64 = 1_000_000_000;

/// Both clients send the same navigation keys before tapping each control.
const PRESSES: [(Role, &str, &[KeyCode]); 2] = [
    (Role::Button, "Settings", &[]),
    (Role::Toggle, "Mute", &TO_MUTE),
];

/// Tab reaches the Audio section and Down scrolls to its Mute row.
const TO_MUTE: [KeyCode; 6] = [
    KeyCode::Tab,
    KeyCode::Tab,
    KeyCode::Tab,
    KeyCode::ArrowDown,
    KeyCode::ArrowDown,
    KeyCode::ArrowDown,
];

/// The centre of the element of `role` named `name` in `frame`.
fn centre(frame: &Frame, role: Role, name: &str) -> Vec2 {
    let element = (frame.resolved.iter())
        .find(|element| element.role == role && frame.name(element.name) == name)
        .unwrap_or_else(|| {
            let names: Vec<&str> = (frame.resolved.iter())
                .filter(|element| element.interactive)
                .map(|element| frame.name(element.name))
                .collect();
            panic!("no {role:?} named {name:?} in the frame; it has {names:?}")
        });
    let min = element.corners.into_iter().reduce(Vec2::min).expect("four");
    let max = element.corners.into_iter().reduce(Vec2::max).expect("four");
    (min + max) / 2.0
}

/// A primary mouse event at `at` in the headless client.
fn pointer(phase: PointerPhase, at: Vec2) -> Input {
    Input::Device(DeviceInput::Pointer(Pointer {
        id: 0,
        kind: PointerKind::Mouse,
        phase,
        position: at,
        button: Button::Primary,
        wheel: Vec2::ZERO,
        modifiers: Modifiers::default(),
    }))
}

/// Where each of `PRESSES` lands, read from a headless client of the phone's size that is
/// pressed the same way, one second apart.
fn press_points() -> Vec<Vec2> {
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Stories(app_client::stories::embedded()));
    // The session thread's list of agents opens the start screen.
    client.handle(Input::Agents(vellum_session::agents()));
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: WIDTH as f32,
            height: HEIGHT as f32,
        },
        scale: 1.0,
        safe_area: Insets::default(),
    }));
    let mut clock = SECOND;
    let mut points = Vec::new();
    for (role, name, keys) in PRESSES {
        for &code in keys {
            client.frame(clock);
            for phase in [KeyPhase::Down, KeyPhase::Up] {
                client.handle(Input::Device(DeviceInput::Key(Key {
                    code,
                    phase,
                    modifiers: Modifiers::default(),
                })));
            }
            clock += SECOND;
        }
        let at = centre(client.frame(clock), role, name);
        client.handle(pointer(PointerPhase::Down, at));
        client.handle(pointer(PointerPhase::Up, at));
        points.push(at);
        clock += SECOND;
    }
    points
}

#[allow(unsafe_code)]
unsafe extern "C" fn woken(context: *mut c_void, _generation: u64) {
    // SAFETY: the context is the test's sender, alive until the app is closed.
    let sender = unsafe { &*context.cast::<Sender<()>>() };
    let _ = sender.send(());
}

/// Draws a frame at `clock` and takes every request the client made, as a host does after each
/// frame: the library acts on a request, such as a save, as the host takes it.
///
/// # Safety
///
/// `app` must come from `vellum_client_new` and not be closed.
#[allow(unsafe_code)]
unsafe fn frame(app: *mut VellumClient, clock: u64) {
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
    unsafe {
        vellum_client_frame(app, clock);
        while vellum_client_next_request(app, &raw mut out) {}
    }
}

/// Starts a phone's live game on `dir`, presses each of `points` one second apart, and closes
/// it.
#[allow(unsafe_code)]
fn play_and_press(dir: &Path, points: &[Vec2]) {
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let (sender, woke) = channel::<()>();
    let config = VellumConfig {
        size: u32::try_from(size_of::<VellumConfig>()).expect("the config is small"),
        fixture: std::ptr::null(),
        data_dir: path.as_ptr(),
        stand_in: std::ptr::null(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: std::ptr::null(),
        stand_in_seed: 0,
        display_hz: 60.0,
        wake: Some(woken),
        context: std::ptr::from_ref(&sender).cast_mut().cast(),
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
    };
    // SAFETY: the config's strings live for the call, and the callback's sender outlives the
    // app, which is closed below.
    let app: *mut VellumClient = unsafe { vellum_client_new(&raw const config) };
    assert!(!app.is_null(), "the phone's live game starts");
    // SAFETY: `app` came from `vellum_client_new` and is used on this thread only.
    unsafe {
        vellum_client_offscreen(app, WIDTH, HEIGHT);
        let mut clock = SECOND;
        // The start screen opens when the session thread's list of agents
        // arrives, which wakes the host. Only a hang reaches this limit.
        while {
            frame(app, clock);
            clock += SECOND;
            !shows(app, PRESSES[0].1)
        } {
            woke.recv_timeout(Duration::from_secs(120))
                .expect("the session's messages wake the host");
        }
        for entry in ["Single Player", "Multiplayer", "Settings", "About"] {
            assert!(
                shows(app, entry),
                "the phone starts on the main menu with {entry}"
            );
        }
        for (at, (_, name, keys)) in points.iter().zip(PRESSES) {
            for &code in keys {
                frame(app, clock);
                press(app, key_value(code));
                clock += SECOND;
            }
            frame(app, clock);
            assert!(shows(app, name), "the phone's client shows {name}");
            for phase in [VELLUM_PHASE_DOWN, VELLUM_PHASE_UP] {
                let event = VellumPointer {
                    id: 0,
                    kind: VELLUM_POINTER_MOUSE,
                    phase,
                    x: at.x,
                    y: at.y,
                    button: VELLUM_BUTTON_PRIMARY,
                    wheel_x: 0.0,
                    wheel_y: 0.0,
                    modifiers: 0,
                };
                vellum_client_pointer(app, event);
            }
            clock += SECOND;
        }
        // The last press is taken, and its save asked for, at the next frame.
        frame(app, clock);
        vellum_client_close(app);
    }
}

/// The `muted` value `settings.json` in `dir` holds.
fn saved_muted(dir: &Path) -> bool {
    let text = std::fs::read_to_string(dir.join(vellum_client::settings::FILE))
        .expect("the settings were written");
    let value: serde_json::Value = serde_json::from_str(&text).expect("the settings are JSON");
    value["muted"].as_bool().expect("the file holds muted")
}

#[test]
fn a_setting_changed_through_the_c_functions_is_saved_and_the_next_client_starts_with_it() {
    // A live app sets the process's write failure hook.
    let _hook = super::write_failures::hook_lock();
    let home = tempfile::tempdir().expect("a temporary phone data folder");
    let dir = home.path();
    let points = press_points();
    play_and_press(dir, &points);
    assert!(
        saved_muted(dir),
        "pressing Mute saved the sound muted before close returned"
    );
    // Mute is a switch, so pressing it in a client that started muted turns the sound back on;
    // in one that started from the defaults it would save `muted` again.
    play_and_press(dir, &points);
    assert!(
        !saved_muted(dir),
        "the second client started muted, so pressing Mute turned the sound on"
    );
    assert!(
        dir.join(vellum_client::settings::BACKUP).exists(),
        "the second client read the saved settings, and backed them up"
    );
}
