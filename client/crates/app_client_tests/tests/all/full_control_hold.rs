//! Full control while its key (Control) or button (the right trigger) is held: the stops sent to
//! the session have full control on until it comes up, the saved setting never changes, and
//! full control's sign shows while it is held.

use app_client::Input;
use app_client::command::{Request, SessionCommand};
use app_client::settings::Settings;
use kit_frame::frame::Role;
use kit_ui::input::{Input as DeviceInput, Key, KeyCode, KeyPhase, Modifiers, PadButton, PadEvent};
use vellum_protocol::StopsSetting;

use super::flat_layer::{client, deciding, prompt};
use super::hud::has;

pub(super) fn control(phase: KeyPhase) -> Input {
    // A platform may report Control's own press with the Control modifier held.
    let modifiers = Modifiers {
        control: phase != KeyPhase::Up,
        ..Modifiers::default()
    };
    Input::Device(DeviceInput::Key(Key {
        code: KeyCode::Control,
        phase,
        modifiers,
    }))
}

pub(super) fn trigger(down: bool) -> Input {
    let button = PadButton::RightTrigger;
    Input::Device(DeviceInput::Pad(if down {
        PadEvent::Down(button)
    } else {
        PadEvent::Up(button)
    }))
}

/// The stops commands queued, and whether any request saved the settings.
pub(super) fn sent(client: &mut app_client::Client) -> (Vec<StopsSetting>, bool) {
    let stops = std::iter::from_fn(|| client.next_command())
        .filter_map(|command| match command {
            SessionCommand::SetStops(_, stops) => Some(stops),
            _ => None,
        })
        .collect();
    let saved = std::iter::from_fn(|| client.next_request())
        .any(|request| matches!(request, Request::SaveSettings(_)));
    (stops, saved)
}

pub(super) fn full_control(stops: &[StopsSetting]) -> Vec<bool> {
    stops.iter().map(|stops| stops.full_control).collect()
}

#[test]
fn holding_control_gives_full_control_until_it_comes_up() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    let _ = sent(&mut client);

    client.handle(control(KeyPhase::Down));
    let (stops, saved) = sent(&mut client);
    assert_eq!(full_control(&stops), [true]);
    assert!(!saved, "the hold saves nothing");
    assert!(client.full_control_held());
    let frame = client.frame(1_000_000);
    assert!(has(frame, Role::Icon, "Full control"), "the sign shows");

    // A held key's repeats change nothing.
    client.handle(control(KeyPhase::Repeat));
    assert_eq!(sent(&mut client), (Vec::new(), false));

    client.handle(control(KeyPhase::Up));
    let (stops, saved) = sent(&mut client);
    assert_eq!(full_control(&stops), [false]);
    assert!(!saved);
    assert!(!client.full_control_held());
    let frame = client.frame(2_000_000);
    assert!(!has(frame, Role::Icon, "Full control"), "the sign hides");
}

#[test]
fn holding_the_right_trigger_gives_full_control_until_it_comes_up() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    let _ = sent(&mut client);

    client.handle(trigger(true));
    assert_eq!(full_control(&sent(&mut client).0), [true]);
    client.handle(trigger(false));
    assert_eq!(full_control(&sent(&mut client).0), [false]);

    // A controller that disconnects while its trigger is held ends the hold.
    client.handle(trigger(true));
    let _ = sent(&mut client);
    client.handle(Input::Device(DeviceInput::Pad(PadEvent::Disconnected)));
    assert_eq!(full_control(&sent(&mut client).0), [false]);
    assert!(!client.full_control_held());
}

#[test]
fn with_the_switch_on_the_hold_changes_nothing() {
    let mut client = client();
    let mut settings = Settings {
        full_control: true,
        ..Settings::default()
    };
    settings.stops.full_control = true;
    client.handle(Input::Settings(settings));
    client.handle(deciding(prompt("Pay {1}{U}")));
    assert_eq!(full_control(&sent(&mut client).0), [true]);

    client.handle(control(KeyPhase::Down));
    assert_eq!(sent(&mut client), (Vec::new(), false));
    client.handle(control(KeyPhase::Up));
    assert_eq!(sent(&mut client), (Vec::new(), false));
}
