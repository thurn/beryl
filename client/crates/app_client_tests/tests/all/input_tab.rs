//! Rebinding keyboard keys and controller buttons from the Settings sheet's Input tab:
//! capture mode, Escape and B cancellation, conflict confirmation, Reset, immediate effect,
//! and persistence through `Request::SaveSettings`.

use app_client::command::Request;
use app_client::settings::Settings;
use app_client::{Client, Input};
use glam::Vec2;
use kit_frame::frame::Role;
use kit_ui::input::{
    Input as DeviceInput, Key, KeyCode, KeyPhase, Modifiers, PadButton, PadEvent, PointerPhase,
};

use super::flat_layer::{centre, client, deciding, edges, find, pointer, prompt};

fn in_game() -> Client {
    let mut client = client();
    client.set_looking(true);
    client.handle(deciding(prompt("Pay {1}{U}")));
    client
}

fn open_input_tab(client: &mut Client) {
    click(client, Role::Button, "Settings");
    click(client, Role::Button, "Input");
}

fn click(client: &mut Client, role: Role, name: &str) {
    for _ in 0..160 {
        let frame = client.frame(1);
        let index = find(frame, role, name);
        let target = centre(frame, index);
        let Some(rows) =
            (frame.resolved.iter()).position(|element| frame.name(element.name) == "settings rows")
        else {
            break;
        };
        let (_, top, _, bottom) = edges(frame, rows);
        if frame.resolved[index].interactive && target.y <= bottom - 4.0 && target.y >= top + 4.0 {
            break;
        }
        let mut wheel = pointer(PointerPhase::Wheel, centre(frame, rows));
        if let Input::Device(DeviceInput::Pointer(pointer)) = &mut wheel {
            pointer.wheel = Vec2::new(
                0.0,
                if target.y > bottom - 4.0 {
                    -160.0
                } else {
                    160.0
                },
            );
        }
        client.handle(wheel);
    }
    let frame = client.frame(1);
    let at = centre(frame, find(frame, role, name));
    client.handle(pointer(PointerPhase::Down, at));
    client.handle(pointer(PointerPhase::Up, at));
}

fn cell_label(client: &mut Client, name: &str) -> String {
    let frame = client.frame(1);
    let index = find(frame, Role::Button, name);
    frame
        .lines
        .iter()
        .filter(|line| line.element as usize == index)
        .map(|line| frame.name(line.words))
        .collect::<Vec<_>>()
        .join(" ")
}

fn has_text(client: &mut Client, text: &str) -> bool {
    let frame = client.frame(1);
    frame
        .resolved
        .iter()
        .any(|element| element.role == Role::Text && frame.name(element.name) == text)
}

fn key_down(client: &mut Client, code: KeyCode) {
    client.handle(Input::Device(DeviceInput::Key(Key {
        code,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    })));
}

fn pad_down(client: &mut Client, button: PadButton) {
    client.handle(Input::Device(DeviceInput::Pad(PadEvent::Down(button))));
}

fn saved(client: &mut Client) -> Option<Settings> {
    let mut last = None;
    while let Some(request) = client.next_request() {
        if let Request::SaveSettings(settings) = request {
            last = Some(settings);
        }
    }
    last
}

#[test]
fn capture_key_into_free_cell_saves_and_updates_label() {
    let mut client = in_game();
    open_input_tab(&mut client);
    let _ = saved(&mut client);

    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "I");
    click(&mut client, Role::Button, "Inspect (Keyboard)");
    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "Press a key");

    key_down(&mut client, KeyCode::K);
    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "K");
    assert!(has_text(&mut client, "Binding saved."));

    let settings = saved(&mut client).expect("rebind saved settings");
    assert_eq!(
        settings
            .input
            .keyboard
            .get("inspect")
            .and_then(Option::as_deref),
        Some("K")
    );
}

#[test]
fn capture_controller_button_into_free_cell_saves_and_updates_label() {
    let mut client = in_game();
    open_input_tab(&mut client);
    let _ = saved(&mut client);

    assert_eq!(cell_label(&mut client, "Go to hand (Controller)"), "None");
    click(&mut client, Role::Button, "Go to hand (Controller)");
    assert_eq!(
        cell_label(&mut client, "Go to hand (Controller)"),
        "Press a button"
    );

    pad_down(&mut client, PadButton::Select);
    assert_eq!(cell_label(&mut client, "Go to hand (Controller)"), "View");
    assert!(has_text(&mut client, "Binding saved."));

    let settings = saved(&mut client).expect("rebind saved settings");
    assert_eq!(
        settings
            .input
            .controller
            .get("group_1")
            .and_then(Option::as_deref),
        Some("select")
    );
}

#[test]
fn escape_and_b_leave_capture_unchanged_and_capture_eats_wrong_device_inputs() {
    let mut client = in_game();
    open_input_tab(&mut client);
    let _ = saved(&mut client);

    // Keyboard capture ignores controller buttons other than B, and Escape cancels without closing
    // the settings sheet.
    click(&mut client, Role::Button, "Inspect (Keyboard)");
    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "Press a key");
    pad_down(&mut client, PadButton::Select);
    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "Press a key");
    key_down(&mut client, KeyCode::Escape);
    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "I");
    assert!(saved(&mut client).is_none());

    // Controller capture ignores keyboard keys other than Escape, and B cancels without closing
    // the settings sheet.
    click(&mut client, Role::Button, "Inspect (Controller)");
    assert_eq!(
        cell_label(&mut client, "Inspect (Controller)"),
        "Press a button"
    );
    key_down(&mut client, KeyCode::K);
    assert_eq!(
        cell_label(&mut client, "Inspect (Controller)"),
        "Press a button"
    );
    pad_down(&mut client, PadButton::East);
    assert_eq!(cell_label(&mut client, "Inspect (Controller)"), "X");
    assert!(saved(&mut client).is_none());
}

#[test]
fn taken_key_shows_conflict_and_is_stored_only_after_second_press() {
    let mut client = in_game();
    open_input_tab(&mut client);
    let _ = saved(&mut client);

    click(&mut client, Role::Button, "Inspect (Keyboard)");
    key_down(&mut client, KeyCode::Space);

    // Conflict is shown, nothing is stored yet, and both cells keep their existing bindings.
    assert!(has_text(
        &mut client,
        "Primary uses Space. Press again to take it."
    ));
    assert!(saved(&mut client).is_none());
    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "I");
    assert_eq!(cell_label(&mut client, "Primary (Keyboard)"), "Space");

    // Pressing the same cell again confirms taking over the binding and unbinds Primary.
    click(&mut client, Role::Button, "Inspect (Keyboard)");
    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "Space");
    assert_eq!(cell_label(&mut client, "Primary (Keyboard)"), "None");
    assert!(has_text(&mut client, "Primary lost its binding."));

    let settings = saved(&mut client).expect("confirmed conflict saved settings");
    assert_eq!(
        settings
            .input
            .keyboard
            .get("inspect")
            .and_then(Option::as_deref),
        Some("Space")
    );
    assert_eq!(settings.input.keyboard.get("primary"), Some(&None));
}

#[test]
fn taken_controller_button_shows_conflict_and_is_stored_after_second_press() {
    let mut client = in_game();
    open_input_tab(&mut client);
    let _ = saved(&mut client);

    // Right trigger is the default full-control hold button: capturing it must not turn on full
    // control and must surface the conflict with Hold Full Control.
    click(&mut client, Role::Button, "Inspect (Controller)");
    pad_down(&mut client, PadButton::RightTrigger);

    assert!(!client.full_control_held());
    assert!(has_text(
        &mut client,
        "Hold Full Control uses Right trigger. Press again to take it."
    ));
    assert!(saved(&mut client).is_none());

    click(&mut client, Role::Button, "Inspect (Controller)");
    assert_eq!(
        cell_label(&mut client, "Inspect (Controller)"),
        "Right trigger"
    );
    assert_eq!(
        cell_label(&mut client, "Hold Full Control (Controller)"),
        "None"
    );
    assert!(has_text(&mut client, "Hold Full Control lost its binding."));
    assert!(saved(&mut client).is_some());
}

#[test]
fn reset_restores_defaults_for_both_devices_and_shows_notice() {
    let mut client = in_game();
    open_input_tab(&mut client);

    click(&mut client, Role::Button, "Inspect (Keyboard)");
    key_down(&mut client, KeyCode::K);
    click(&mut client, Role::Button, "Go to hand (Controller)");
    pad_down(&mut client, PadButton::Select);
    let _ = saved(&mut client);

    click(&mut client, Role::Button, "Reset");
    assert_eq!(cell_label(&mut client, "Inspect (Keyboard)"), "I");
    assert_eq!(cell_label(&mut client, "Go to hand (Controller)"), "None");
    assert!(has_text(&mut client, "Bindings reset."));

    let settings = saved(&mut client).expect("reset saved settings");
    assert!(settings.input.keyboard.is_empty());
    assert!(settings.input.controller.is_empty());
}

#[test]
fn new_binding_takes_effect_at_once_and_survives_save_and_load() {
    let mut live = in_game();
    // Before rebinding, P does not press the orange button.
    while live.next_command().is_some() {}
    key_down(&mut live, KeyCode::P);
    assert!(live.next_command().is_none());

    open_input_tab(&mut live);
    let _ = saved(&mut live);

    click(&mut live, Role::Button, "Primary (Keyboard)");
    key_down(&mut live, KeyCode::P);
    let settings = saved(&mut live).expect("primary rebind saved");

    // Close settings and verify P now acts as Primary at once.
    click(&mut live, Role::Button, "close");
    while live.next_command().is_some() {}
    key_down(&mut live, KeyCode::P);
    assert!(live.next_command().is_some());

    // Loading the saved settings into a new client restores the rebound key.
    let mut restored = in_game();
    restored.handle(Input::Settings(settings));
    open_input_tab(&mut restored);
    assert_eq!(cell_label(&mut restored, "Primary (Keyboard)"), "P");
}

#[test]
fn manual_table_and_lobby_commands_rebind_keyboard_controller_and_detect_conflicts() {
    let mut client = in_game();
    open_input_tab(&mut client);
    let _ = saved(&mut client);

    // Rebind a manual table command's keyboard and controller cells.
    click(&mut client, Role::Button, "Draw (Keyboard)");
    assert_eq!(cell_label(&mut client, "Draw (Keyboard)"), "Press a key");
    key_down(&mut client, KeyCode::F1);
    assert_eq!(cell_label(&mut client, "Draw (Keyboard)"), "F1");
    assert!(has_text(&mut client, "Binding saved."));
    let settings = saved(&mut client).expect("table keyboard rebind saved");
    assert_eq!(
        settings
            .input
            .keyboard
            .get("library.draw")
            .and_then(Option::as_deref),
        Some("F1")
    );

    assert_eq!(cell_label(&mut client, "Draw (Controller)"), "None");
    click(&mut client, Role::Button, "Draw (Controller)");
    assert_eq!(
        cell_label(&mut client, "Draw (Controller)"),
        "Press a button"
    );
    pad_down(&mut client, PadButton::Select);
    assert_eq!(cell_label(&mut client, "Draw (Controller)"), "View");
    assert!(has_text(&mut client, "Binding saved."));
    let settings = saved(&mut client).expect("table controller rebind saved");
    assert_eq!(
        settings
            .input
            .controller
            .get("library.draw")
            .and_then(Option::as_deref),
        Some("select")
    );

    // Keyboard conflict between two manual table commands requires confirmation.
    click(&mut client, Role::Button, "Shuffle (Keyboard)");
    key_down(&mut client, KeyCode::F1);
    assert!(has_text(
        &mut client,
        "Draw uses F1. Press again to take it."
    ));
    assert!(saved(&mut client).is_none());
    click(&mut client, Role::Button, "Shuffle (Keyboard)");
    assert_eq!(cell_label(&mut client, "Shuffle (Keyboard)"), "F1");
    assert_eq!(cell_label(&mut client, "Draw (Keyboard)"), "None");
    assert!(has_text(&mut client, "Draw lost its binding."));
    let settings = saved(&mut client).expect("confirmed table keyboard conflict saved");
    assert_eq!(
        settings
            .input
            .keyboard
            .get("library.shuffle")
            .and_then(Option::as_deref),
        Some("F1")
    );
    assert_eq!(settings.input.keyboard.get("library.draw"), Some(&None));

    // Controller conflict between two manual table commands requires confirmation.
    click(&mut client, Role::Button, "Shuffle (Controller)");
    pad_down(&mut client, PadButton::Select);
    assert!(has_text(
        &mut client,
        "Draw uses View. Press again to take it."
    ));
    assert!(saved(&mut client).is_none());
    click(&mut client, Role::Button, "Shuffle (Controller)");
    assert_eq!(cell_label(&mut client, "Shuffle (Controller)"), "View");
    assert_eq!(cell_label(&mut client, "Draw (Controller)"), "None");
    assert!(has_text(&mut client, "Draw lost its binding."));
    let settings = saved(&mut client).expect("confirmed table controller conflict saved");
    assert_eq!(
        settings
            .input
            .controller
            .get("library.shuffle")
            .and_then(Option::as_deref),
        Some("select")
    );
    assert_eq!(settings.input.controller.get("library.draw"), Some(&None));

    // Manual lobby commands are also editable in both columns.
    click(&mut client, Role::Button, "Ready (Keyboard)");
    key_down(&mut client, KeyCode::F2);
    assert_eq!(cell_label(&mut client, "Ready (Keyboard)"), "F2");
    click(&mut client, Role::Button, "Ready (Controller)");
    pad_down(&mut client, PadButton::Select);
    assert_eq!(cell_label(&mut client, "Ready (Controller)"), "View");
    let settings = saved(&mut client).expect("lobby rebinds saved");
    assert_eq!(
        settings
            .input
            .keyboard
            .get("lobby.ready")
            .and_then(Option::as_deref),
        Some("F2")
    );
    assert_eq!(
        settings
            .input
            .controller
            .get("lobby.ready")
            .and_then(Option::as_deref),
        Some("select")
    );
}
