//! A table of winit events and the library events each becomes.

use winit::event::{DeviceId, Force, Modifiers, Touch};

use super::*;

/// A window of 1600 by 900 points at two pixels per point.
fn translator() -> Translator {
    Translator::new(PhysicalSize::new(3200, 1800), 2.0)
}

fn moved(x: f64, y: f64) -> WindowEvent {
    WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(x, y),
    }
}

fn button(state: ElementState, button: MouseButton) -> WindowEvent {
    WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state,
        button,
    }
}

fn modifiers(state: ModifiersState) -> WindowEvent {
    WindowEvent::ModifiersChanged(Modifiers::from(state))
}

fn mouse(phase: u32, button: u32, x: f32, y: f32, modifiers: u32) -> Event {
    Event::Pointer(VellumPointer {
        id: 0,
        kind: VELLUM_POINTER_MOUSE,
        phase,
        x,
        y,
        button,
        wheel_x: 0.0,
        wheel_y: 0.0,
        modifiers,
    })
}

#[test]
fn mouse_events_become_pointers_in_points() {
    let mut translator = translator();
    let table = [
        (
            moved(200.0, 100.0),
            Some(mouse(VELLUM_PHASE_MOVE, VELLUM_BUTTON_NONE, 100.0, 50.0, 0)),
        ),
        (
            button(ElementState::Pressed, MouseButton::Left),
            Some(mouse(
                VELLUM_PHASE_DOWN,
                VELLUM_BUTTON_PRIMARY,
                100.0,
                50.0,
                0,
            )),
        ),
        (
            button(ElementState::Released, MouseButton::Left),
            Some(mouse(
                VELLUM_PHASE_UP,
                VELLUM_BUTTON_PRIMARY,
                100.0,
                50.0,
                0,
            )),
        ),
        (
            modifiers(ModifiersState::SHIFT | ModifiersState::SUPER),
            None,
        ),
        (
            button(ElementState::Pressed, MouseButton::Right),
            Some(mouse(
                VELLUM_PHASE_DOWN,
                VELLUM_BUTTON_SECONDARY,
                100.0,
                50.0,
                VELLUM_SHIFT | VELLUM_COMMAND,
            )),
        ),
        (
            button(ElementState::Pressed, MouseButton::Middle),
            Some(mouse(
                VELLUM_PHASE_DOWN,
                VELLUM_BUTTON_MIDDLE,
                100.0,
                50.0,
                VELLUM_SHIFT | VELLUM_COMMAND,
            )),
        ),
        (button(ElementState::Pressed, MouseButton::Back), None),
        (modifiers(ModifiersState::empty()), None),
        (
            WindowEvent::CursorLeft {
                device_id: DeviceId::dummy(),
            },
            Some(mouse(
                VELLUM_PHASE_LEAVE,
                VELLUM_BUTTON_NONE,
                100.0,
                50.0,
                0,
            )),
        ),
    ];
    for (event, expected) in table {
        assert_eq!(translator.window_event(&event), expected, "{event:?}");
    }
}

#[test]
fn window_focus_reaches_the_host() {
    let mut translator = translator();
    for focused in [false, true] {
        assert_eq!(
            translator.window_event(&WindowEvent::Focused(focused)),
            Some(Event::Focused(focused))
        );
    }
}

#[test]
fn a_wheel_keeps_the_unit_the_system_reports() {
    let mut translator = translator();
    translator.window_event(&moved(20.0, 40.0));
    let wheel = |delta| WindowEvent::MouseWheel {
        device_id: DeviceId::dummy(),
        delta,
        phase: TouchPhase::Moved,
    };
    let Some(Event::Wheel(lines, unit)) =
        translator.window_event(&wheel(MouseScrollDelta::LineDelta(0.0, -3.0)))
    else {
        panic!("a wheel turn")
    };
    assert_eq!(unit, VELLUM_WHEEL_LINES);
    assert_eq!(
        (lines.phase, lines.x, lines.y),
        (VELLUM_PHASE_WHEEL, 10.0, 20.0)
    );
    assert_eq!((lines.wheel_x, lines.wheel_y), (0.0, -3.0));
    let Some(Event::Wheel(pixels, unit)) = translator.window_event(&wheel(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(8.0, 30.0)),
    )) else {
        panic!("a wheel turn")
    };
    assert_eq!(unit, VELLUM_WHEEL_PIXELS);
    assert_eq!((pixels.wheel_x, pixels.wheel_y), (4.0, 15.0));
}

#[test]
fn touches_are_numbered_from_one() {
    let mut translator = translator();
    let touch = |id, phase| {
        WindowEvent::Touch(Touch {
            device_id: DeviceId::dummy(),
            phase,
            location: PhysicalPosition::new(40.0, 60.0),
            force: None::<Force>,
            id,
        })
    };
    let table = [
        (
            0,
            TouchPhase::Started,
            VELLUM_PHASE_DOWN,
            VELLUM_BUTTON_PRIMARY,
            1,
        ),
        (
            3,
            TouchPhase::Moved,
            VELLUM_PHASE_MOVE,
            VELLUM_BUTTON_NONE,
            4,
        ),
        (
            254,
            TouchPhase::Ended,
            VELLUM_PHASE_UP,
            VELLUM_BUTTON_PRIMARY,
            255,
        ),
        (
            255,
            TouchPhase::Cancelled,
            VELLUM_PHASE_CANCEL,
            VELLUM_BUTTON_NONE,
            1,
        ),
    ];
    for (id, phase, vellum_phase, button, vellum_id) in table {
        let Some(Event::Pointer(pointer)) = translator.window_event(&touch(id, phase)) else {
            panic!("a touch is a pointer")
        };
        assert_eq!(pointer.kind, VELLUM_POINTER_TOUCH);
        assert_eq!(
            (pointer.id, pointer.phase, pointer.button),
            (vellum_id, vellum_phase, button)
        );
        assert_eq!((pointer.x, pointer.y), (20.0, 30.0));
    }
}

#[test]
fn keys_are_mapped_by_position() {
    let mut translator = translator();
    translator.window_event(&modifiers(ModifiersState::CONTROL));
    let key = |code, state, repeat| translator.key(PhysicalKey::Code(code), state, repeat);
    let table = [
        (
            KeyCode::KeyA,
            ElementState::Pressed,
            false,
            Some((0, VELLUM_KEY_DOWN)),
        ),
        (
            KeyCode::KeyZ,
            ElementState::Pressed,
            true,
            Some((25, VELLUM_KEY_REPEAT)),
        ),
        (
            KeyCode::Digit7,
            ElementState::Released,
            false,
            Some((33, VELLUM_KEY_UP)),
        ),
        (
            KeyCode::NumpadEnter,
            ElementState::Pressed,
            false,
            Some((36, VELLUM_KEY_DOWN)),
        ),
        (
            KeyCode::Escape,
            ElementState::Pressed,
            false,
            Some((37, VELLUM_KEY_DOWN)),
        ),
        (
            KeyCode::ArrowRight,
            ElementState::Pressed,
            false,
            Some((45, VELLUM_KEY_DOWN)),
        ),
        (
            KeyCode::BrowserBack,
            ElementState::Pressed,
            false,
            Some((46, VELLUM_KEY_DOWN)),
        ),
        (KeyCode::F11, ElementState::Pressed, false, None),
        (KeyCode::CapsLock, ElementState::Pressed, false, None),
    ];
    for (code, state, repeat, expected) in table {
        let expected = expected.map(|(code, phase)| {
            Event::Key(VellumKey {
                code,
                phase,
                modifiers: VELLUM_CONTROL,
            })
        });
        assert_eq!(key(code, state, repeat), expected, "{code:?}");
    }
}

#[test]
fn typing_inserts_text_but_chords_and_control_characters_do_not() {
    let mut translator = translator();
    assert_eq!(
        translator.typed(Some("é"), ElementState::Pressed),
        Some(Event::Insert("é".into()))
    );
    assert_eq!(translator.typed(Some("é"), ElementState::Released), None);
    assert_eq!(translator.typed(Some("\r"), ElementState::Pressed), None);
    translator.window_event(&modifiers(ModifiersState::SUPER));
    assert_eq!(translator.typed(Some("v"), ElementState::Pressed), None);
}

#[test]
fn an_input_method_composes_and_commits() {
    let mut translator = translator();
    let table = [
        (
            Ime::Preedit("かな".into(), Some((0, 3))),
            Some(Event::Preedit("かな".into())),
        ),
        (
            Ime::Commit("仮名".into()),
            Some(Event::Insert("仮名".into())),
        ),
        (Ime::Disabled, Some(Event::Preedit(String::new()))),
        (Ime::Enabled, None),
    ];
    for (ime, expected) in table {
        assert_eq!(translator.window_event(&WindowEvent::Ime(ime)), expected);
    }
}

#[test]
fn a_resize_asks_for_the_surface_again() {
    let mut translator = translator();
    let event = WindowEvent::Resized(PhysicalSize::new(1000, 500));
    assert_eq!(translator.window_event(&event), Some(Event::Surface));
    assert_eq!(translator.size(), PhysicalSize::new(1000, 500));
}

#[test]
fn a_drag_follows_the_sampled_position_while_a_button_is_held() {
    let mut translator = translator();
    translator.sample_while_held();
    translator.window_event(&moved(100.0, 100.0));
    translator.window_event(&button(ElementState::Pressed, MouseButton::Left));
    assert_eq!(translator.window_event(&moved(120.0, 100.0)), None);
    assert_eq!(
        translator.sampled(PhysicalPosition::new(140.0, 100.0)),
        Some(mouse(VELLUM_PHASE_MOVE, VELLUM_BUTTON_NONE, 70.0, 50.0, 0))
    );
    assert_eq!(
        translator.sampled(PhysicalPosition::new(140.0, 100.0)),
        None
    );
    translator.window_event(&button(ElementState::Released, MouseButton::Left));
    assert_eq!(
        translator.sampled(PhysicalPosition::new(160.0, 100.0)),
        None
    );
}

#[test]
fn fullscreen_keys() {
    let f = PhysicalKey::Code(KeyCode::KeyF);
    assert!(is_fullscreen_key(PhysicalKey::Code(KeyCode::F11), 0));
    assert_eq!(
        is_fullscreen_key(f, VELLUM_CONTROL | VELLUM_COMMAND),
        cfg!(target_os = "macos")
    );
    assert!(!is_fullscreen_key(f, VELLUM_COMMAND));
}

/// Every key the developer host binds beyond the first 47 codes reaches the library as the code
/// the header gives it, and the library's `KEY_CODES` table (checked in `vellum_client`'s
/// `key_parity` test) maps that code back to the same client key the developer host sends.
#[test]
fn keys_the_developer_host_binds_reach_the_library() {
    let translator = translator();
    let table = [
        (KeyCode::Home, 47),
        (KeyCode::End, 48),
        (KeyCode::PageUp, 49),
        (KeyCode::PageDown, 50),
        (KeyCode::F1, 51),
        (KeyCode::F2, 52),
        (KeyCode::F3, 53),
        (KeyCode::F4, 54),
        (KeyCode::F5, 55),
        (KeyCode::F6, 56),
        (KeyCode::F7, 57),
        (KeyCode::F8, 58),
        (KeyCode::F9, 59),
        (KeyCode::F10, 60),
        (KeyCode::F12, 61),
        (KeyCode::Minus, 62),
        (KeyCode::Equal, 63),
        (KeyCode::Comma, 64),
        (KeyCode::Period, 65),
        (KeyCode::Slash, 66),
        (KeyCode::BracketLeft, 67),
        (KeyCode::BracketRight, 68),
        (KeyCode::Backslash, 69),
        (KeyCode::ControlLeft, 70),
        (KeyCode::ControlRight, 70),
    ];
    for (code, expected) in table {
        assert_eq!(
            translator.key(PhysicalKey::Code(code), ElementState::Pressed, false),
            Some(Event::Key(VellumKey {
                code: expected,
                phase: VELLUM_KEY_DOWN,
                modifiers: 0,
            })),
            "{code:?}"
        );
    }
}

/// F11 and the fullscreen chord stay in the host: the library gets no code for F11.
#[test]
fn host_only_shortcuts_are_not_forwarded() {
    let translator = translator();
    assert!(is_fullscreen_key(PhysicalKey::Code(KeyCode::F11), 0));
    assert_eq!(
        translator.key(
            PhysicalKey::Code(KeyCode::F11),
            ElementState::Pressed,
            false
        ),
        None
    );
}
