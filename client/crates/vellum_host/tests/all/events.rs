//! Each winit event the desktop host takes becomes the `Input` docs/vellum-3d.md's "Hosts"
//! gives, in logical points, on a window at 2 pixels per point.

use app_client::Input;
use glam::Vec2;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{
    Button, Insets, Key, KeyCode, KeyPhase, Modifiers, Pointer, PointerKind, PointerPhase, Size,
    TextChange,
};
use vellum_host::{Translator, is_fullscreen_key};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{
    DeviceId, ElementState, Ime, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent,
};
use winit::keyboard::{KeyCode as WinitKey, ModifiersState, NativeKeyCode, PhysicalKey};

const DEVICE: DeviceId = DeviceId::dummy();

fn wheel_notch_points() -> f32 {
    crate::test_data::data().pointer.wheel_notch_points
}

fn translate(translator: &mut Translator, event: &WindowEvent) -> Option<app_client::Input> {
    translator.window_event(event, wheel_notch_points())
}

fn translator() -> Translator {
    Translator::new(PhysicalSize::new(2880, 1800), 2.0)
}

fn mouse(phase: PointerPhase, position: Vec2, button: Button, wheel: Vec2) -> Input {
    Input::Device(DeviceInput::Pointer(Pointer {
        id: 0,
        kind: PointerKind::Mouse,
        phase,
        position,
        button,
        wheel,
        modifiers: Modifiers::default(),
    }))
}

fn surface(width: f32, height: f32, scale: f32) -> Input {
    Input::Device(DeviceInput::Surface {
        size: Size { width, height },
        scale,
        safe_area: Insets::default(),
    })
}

#[test]
fn a_resize_and_a_new_scale_give_the_surface_in_points() {
    let mut translator = translator();
    let resized = WindowEvent::Resized(PhysicalSize::new(2000, 1000));
    assert_eq!(
        translate(&mut translator, &resized),
        Some(surface(1000.0, 500.0, 2.0))
    );
    assert_eq!(translator.scale_changed(1.0), surface(2000.0, 1000.0, 1.0));
}

#[test]
fn the_mouse_moves_presses_scrolls_and_leaves_in_points() {
    let mut translator = translator();
    let at = Vec2::new(100.0, 50.0);
    let moved = WindowEvent::CursorMoved {
        device_id: DEVICE,
        position: PhysicalPosition::new(200.0, 100.0),
    };
    assert_eq!(
        translate(&mut translator, &moved),
        Some(mouse(PointerPhase::Move, at, Button::None, Vec2::ZERO))
    );
    for (button, expected) in [
        (MouseButton::Left, Button::Primary),
        (MouseButton::Right, Button::Secondary),
        (MouseButton::Middle, Button::Middle),
    ] {
        for (state, phase) in [
            (ElementState::Pressed, PointerPhase::Down),
            (ElementState::Released, PointerPhase::Up),
        ] {
            let event = WindowEvent::MouseInput {
                device_id: DEVICE,
                state,
                button,
            };
            assert_eq!(
                translate(&mut translator, &event),
                Some(mouse(phase, at, expected, Vec2::ZERO))
            );
        }
    }
    let back = WindowEvent::MouseInput {
        device_id: DEVICE,
        state: ElementState::Pressed,
        button: MouseButton::Back,
    };
    assert_eq!(translate(&mut translator, &back), None);
    let lines = WindowEvent::MouseWheel {
        device_id: DEVICE,
        delta: MouseScrollDelta::LineDelta(0.0, -2.0),
        phase: TouchPhase::Moved,
    };
    assert_eq!(
        translate(&mut translator, &lines),
        Some(mouse(
            PointerPhase::Wheel,
            at,
            Button::None,
            Vec2::new(0.0, -2.0 * wheel_notch_points())
        ))
    );
    let pixels = WindowEvent::MouseWheel {
        device_id: DEVICE,
        delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(20.0, 40.0)),
        phase: TouchPhase::Moved,
    };
    assert_eq!(
        translate(&mut translator, &pixels),
        Some(mouse(
            PointerPhase::Wheel,
            at,
            Button::None,
            Vec2::new(10.0, 20.0)
        ))
    );
    let left = WindowEvent::CursorLeft { device_id: DEVICE };
    assert_eq!(
        translate(&mut translator, &left),
        Some(mouse(PointerPhase::Leave, at, Button::None, Vec2::ZERO))
    );
}

#[test]
fn a_finger_touches_moves_and_lifts_as_its_own_pointer() {
    let mut translator = translator();
    for (phase, expected, button) in [
        (TouchPhase::Started, PointerPhase::Down, Button::Primary),
        (TouchPhase::Moved, PointerPhase::Move, Button::None),
        (TouchPhase::Ended, PointerPhase::Up, Button::Primary),
        (TouchPhase::Cancelled, PointerPhase::Cancel, Button::None),
    ] {
        let event = WindowEvent::Touch(Touch {
            device_id: DEVICE,
            phase,
            location: PhysicalPosition::new(60.0, 80.0),
            force: None,
            id: 3,
        });
        assert_eq!(
            translate(&mut translator, &event),
            Some(Input::Device(DeviceInput::Pointer(Pointer {
                id: 4,
                kind: PointerKind::Touch,
                phase: expected,
                position: Vec2::new(30.0, 40.0),
                button,
                wheel: Vec2::ZERO,
                modifiers: Modifiers::default(),
            })))
        );
    }
}

#[test]
fn keys_carry_their_phase_and_the_held_modifiers() {
    let mut translator = translator();
    let held =
        WindowEvent::ModifiersChanged((ModifiersState::SHIFT | ModifiersState::SUPER).into());
    assert_eq!(translate(&mut translator, &held), None);
    let modifiers = Modifiers {
        shift: true,
        command: true,
        ..Modifiers::default()
    };
    let key = PhysicalKey::Code(WinitKey::KeyA);
    for (state, repeat, phase) in [
        (ElementState::Pressed, false, KeyPhase::Down),
        (ElementState::Pressed, true, KeyPhase::Repeat),
        (ElementState::Released, false, KeyPhase::Up),
    ] {
        assert_eq!(
            translator.key(key, state, repeat),
            Some(Input::Device(DeviceInput::Key(Key {
                code: KeyCode::A,
                phase,
                modifiers,
            })))
        );
    }
    for (winit, code) in [
        (WinitKey::Digit7, KeyCode::Digit7),
        (WinitKey::Enter, KeyCode::Enter),
        (WinitKey::NumpadEnter, KeyCode::Enter),
        (WinitKey::Escape, KeyCode::Escape),
        (WinitKey::ArrowLeft, KeyCode::ArrowLeft),
        (WinitKey::Home, KeyCode::Home),
        (WinitKey::End, KeyCode::End),
        (WinitKey::BrowserBack, KeyCode::Back),
    ] {
        let Some(Input::Device(DeviceInput::Key(key))) =
            translator.key(PhysicalKey::Code(winit), ElementState::Pressed, false)
        else {
            panic!("{winit:?} is not mapped");
        };
        assert_eq!(key.code, code);
    }
}

#[test]
fn keys_vellum_does_not_bind_are_dropped() {
    let translator = translator();
    for key in [
        PhysicalKey::Code(WinitKey::F11),
        PhysicalKey::Code(WinitKey::CapsLock),
        PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
    ] {
        assert_eq!(translator.key(key, ElementState::Pressed, false), None);
    }
}

#[test]
fn f11_toggles_fullscreen_and_so_does_control_command_f_on_macos() {
    assert!(is_fullscreen_key(
        PhysicalKey::Code(WinitKey::F11),
        false,
        false
    ));
    let f = PhysicalKey::Code(WinitKey::KeyF);
    assert_eq!(is_fullscreen_key(f, true, true), cfg!(target_os = "macos"));
    assert!(!is_fullscreen_key(f, false, true));
    assert!(!is_fullscreen_key(f, true, false));
}

#[test]
fn an_input_method_commits_and_composes_text_in_the_edited_field() {
    let mut translator = translator();
    assert_eq!(
        translate(
            &mut translator,
            &WindowEvent::Ime(Ime::Commit("か".to_owned()))
        ),
        Some(Input::Device(DeviceInput::Text(TextChange::Insert(
            "か".to_owned()
        ))))
    );
    assert_eq!(
        translate(
            &mut translator,
            &WindowEvent::Ime(Ime::Preedit("ka".to_owned(), None))
        ),
        Some(Input::Device(DeviceInput::Text(TextChange::Preedit(
            "ka".to_owned()
        ))))
    );
    assert_eq!(
        translate(&mut translator, &WindowEvent::Ime(Ime::Disabled)),
        Some(Input::Device(DeviceInput::Text(TextChange::Preedit(
            String::new()
        ))))
    );
    assert_eq!(
        translate(&mut translator, &WindowEvent::Ime(Ime::Enabled)),
        None
    );
}

#[test]
fn a_key_types_its_text_unless_it_is_a_chord_or_a_control_character() {
    let mut translator = translator();
    let typed =
        |translator: &Translator, text: &str| translator.typed(Some(text), ElementState::Pressed);
    assert_eq!(
        typed(&translator, "a"),
        Some(Input::Device(DeviceInput::Text(TextChange::Insert(
            "a".to_owned()
        ))))
    );
    assert_eq!(typed(&translator, "\r"), None, "Return");
    assert_eq!(typed(&translator, "\u{8}"), None, "Backspace");
    assert_eq!(translator.typed(Some("a"), ElementState::Released), None);
    let command = WindowEvent::ModifiersChanged(ModifiersState::SUPER.into());
    translate(&mut translator, &command);
    assert_eq!(
        typed(&translator, "c"),
        None,
        "Cmd+C copies, and types nothing"
    );
}

fn moved(x: f64, y: f64) -> WindowEvent {
    WindowEvent::CursorMoved {
        device_id: DEVICE,
        position: PhysicalPosition::new(x, y),
    }
}

fn left(state: ElementState) -> WindowEvent {
    WindowEvent::MouseInput {
        device_id: DEVICE,
        state,
        button: MouseButton::Left,
    }
}

/// A bug report's frame log showed a drag's move events reaching the app up to 107 ms late and
/// in bursts, so the dragged card trailed the cursor. While a button is held, the card follows
/// the position the host reads from the system, and the late events, which say where the
/// pointer was, move nothing.
#[test]
fn a_held_button_follows_the_system_pointer_not_late_moves() {
    let mut translator = translator();
    translator.sample_while_held();
    let start = Vec2::new(400.0, 470.0);
    assert_eq!(
        translate(&mut translator, &moved(800.0, 940.0)),
        Some(mouse(PointerPhase::Move, start, Button::None, Vec2::ZERO))
    );
    assert_eq!(
        translator.sampled(PhysicalPosition::new(900.0, 900.0)),
        None
    );
    assert_eq!(
        translate(&mut translator, &left(ElementState::Pressed)),
        Some(mouse(
            PointerPhase::Down,
            start,
            Button::Primary,
            Vec2::ZERO
        ))
    );
    // The system's pointer has gone on ahead of the events that have arrived.
    let now = Vec2::new(560.0, 250.0);
    assert_eq!(
        translator.sampled(PhysicalPosition::new(1120.0, 500.0)),
        Some(mouse(PointerPhase::Move, now, Button::None, Vec2::ZERO))
    );
    assert_eq!(
        translator.sampled(PhysicalPosition::new(1120.0, 500.0)),
        None
    );
    for (x, y) in [(806.0, 920.0), (875.0, 801.0), (987.0, 650.0)] {
        assert_eq!(translate(&mut translator, &moved(x, y)), None);
    }
    // The release happens where its own event says, after the last late move.
    assert_eq!(
        translate(&mut translator, &left(ElementState::Released)),
        Some(mouse(
            PointerPhase::Up,
            Vec2::new(493.5, 325.0),
            Button::Primary,
            Vec2::ZERO
        ))
    );
    assert_eq!(
        translator.sampled(PhysicalPosition::new(1200.0, 400.0)),
        None
    );
    assert_eq!(
        translate(&mut translator, &moved(1200.0, 400.0)),
        Some(mouse(
            PointerPhase::Move,
            Vec2::new(600.0, 200.0),
            Button::None,
            Vec2::ZERO
        ))
    );
}

/// A host that cannot read the system's pointer gets every move event, held or not.
#[test]
fn without_sampling_a_drag_moves_with_its_events() {
    let mut translator = translator();
    translate(&mut translator, &left(ElementState::Pressed));
    assert_eq!(
        translator.sampled(PhysicalPosition::new(100.0, 100.0)),
        None
    );
    assert_eq!(
        translate(&mut translator, &moved(300.0, 200.0)),
        Some(mouse(
            PointerPhase::Move,
            Vec2::new(150.0, 100.0),
            Button::None,
            Vec2::ZERO
        ))
    );
}
