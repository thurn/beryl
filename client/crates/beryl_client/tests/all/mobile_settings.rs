//! A phone's settings, as its host drives them through the C functions: a setting the player
//! changes is in `settings.json` in the host's data folder once `beryl_client_close` returns,
//! and the next client started on that folder starts with it.
//!
//! The C functions cannot say where a control is, so each press goes where a headless client of
//! the same window size draws the control after the same presses.

use std::ffi::{CString, c_void};
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use app_client::{Client, Config, Input};
use beryl_client::ffi::{
    BERYL_BUTTON_PRIMARY, BERYL_MODE_MOBILE, BERYL_PHASE_DOWN, BERYL_PHASE_UP, BERYL_POINTER_MOUSE,
    BerylClient, BerylConfig, BerylPointer, BerylRequest, beryl_client_close, beryl_client_frame,
    beryl_client_new, beryl_client_next_request, beryl_client_offscreen, beryl_client_pointer,
    shows,
};
use glam::Vec2;
use kit_frame::frame::{Frame, Role};
use kit_ui::input::{
    Button, Input as DeviceInput, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Size,
};

/// The phone window both clients draw in, in points at a scale of 1, as
/// `beryl_client_offscreen` gives it.
const WIDTH: u32 = 390;
const HEIGHT: u32 = 844;
/// A second, in the nanoseconds a frame's clock counts: long enough for the sheet to settle
/// after each press.
const SECOND: u64 = 1_000_000_000;

/// The controls pressed, in order: the start screen's sound button, which opens the settings
/// sheet, the sheet's Audio tab and its Mute switch.
const PRESSES: [(Role, &str); 3] = [
    (Role::Button, "Sound"),
    (Role::Button, "Audio"),
    (Role::Toggle, "Mute"),
];

/// A folder of this test's own, empty.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("beryl-client-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder is made");
    dir
}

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
    client.handle(Input::Agents(beryl_session::agents()));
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
    for (role, name) in PRESSES {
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
/// `app` must come from `beryl_client_new` and not be closed.
#[allow(unsafe_code)]
unsafe fn frame(app: *mut BerylClient, clock: u64) {
    let mut out = BerylRequest {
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
        beryl_client_frame(app, clock);
        while beryl_client_next_request(app, &raw mut out) {}
    }
}

/// Starts a phone's live game on `dir`, presses each of `points` one second apart, and closes
/// it.
#[allow(unsafe_code)]
fn play_and_press(dir: &Path, points: &[Vec2]) {
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let (sender, woke) = channel::<()>();
    let config = BerylConfig {
        size: u32::try_from(size_of::<BerylConfig>()).expect("the config is small"),
        fixture: std::ptr::null(),
        data_dir: path.as_ptr(),
        stand_in: std::ptr::null(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: std::ptr::null(),
        stand_in_seed: 0,
        display_hz: 60.0,
        wake: Some(woken),
        context: std::ptr::from_ref(&sender).cast_mut().cast(),
        mode: BERYL_MODE_MOBILE,
        version_dir: std::ptr::null(),
        handoff: std::ptr::null(),
        handoff_len: 0,
        wake_generation: 0,
        channel: std::ptr::null(),
    };
    // SAFETY: the config's strings live for the call, and the callback's sender outlives the
    // app, which is closed below.
    let app: *mut BerylClient = unsafe { beryl_client_new(&raw const config) };
    assert!(!app.is_null(), "the phone's live game starts");
    // SAFETY: `app` came from `beryl_client_new` and is used on this thread only.
    unsafe {
        beryl_client_offscreen(app, WIDTH, HEIGHT);
        let mut clock = SECOND;
        // The start screen, with its sound button, opens when the session thread's list of agents
        // arrives, which wakes the host. Only a hang reaches this limit.
        while {
            frame(app, clock);
            clock += SECOND;
            !shows(app, PRESSES[0].1)
        } {
            woke.recv_timeout(Duration::from_secs(120))
                .expect("the session's messages wake the host");
        }
        for (at, (_, name)) in points.iter().zip(PRESSES) {
            frame(app, clock);
            assert!(shows(app, name), "the phone's client shows {name}");
            for phase in [BERYL_PHASE_DOWN, BERYL_PHASE_UP] {
                let event = BerylPointer {
                    id: 0,
                    kind: BERYL_POINTER_MOUSE,
                    phase,
                    x: at.x,
                    y: at.y,
                    button: BERYL_BUTTON_PRIMARY,
                    wheel_x: 0.0,
                    wheel_y: 0.0,
                    modifiers: 0,
                };
                beryl_client_pointer(app, event);
            }
            clock += SECOND;
        }
        // The last press is taken, and its save asked for, at the next frame.
        frame(app, clock);
        beryl_client_close(app);
    }
}

/// The `muted` value `settings.json` in `dir` holds.
fn saved_muted(dir: &Path) -> bool {
    let text = std::fs::read_to_string(dir.join(beryl_client::settings::FILE))
        .expect("the settings were written");
    let value: serde_json::Value = serde_json::from_str(&text).expect("the settings are JSON");
    value["muted"].as_bool().expect("the file holds muted")
}

#[test]
fn a_setting_changed_through_the_c_functions_is_saved_and_the_next_client_starts_with_it() {
    // A live app sets the process's write failure hook.
    let _hook = super::write_failures::hook_lock();
    let dir = folder("mobile-settings");
    let points = press_points();
    play_and_press(&dir, &points);
    assert!(
        saved_muted(&dir),
        "pressing Mute saved the sound muted before close returned"
    );
    // Mute is a switch, so pressing it in a client that started muted turns the sound back on;
    // in one that started from the defaults it would save `muted` again.
    play_and_press(&dir, &points);
    assert!(
        !saved_muted(&dir),
        "the second client started muted, so pressing Mute turned the sound on"
    );
    assert!(
        dir.join(beryl_client::settings::BACKUP).exists(),
        "the second client read the saved settings, and backed them up"
    );
}
