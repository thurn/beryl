//! What a controller disconnecting or the window losing focus releases. The host sends an up
//! for each key and button still down when either happens, and says which happened. The
//! full-control hold ends by the same path a real up takes, an up the client never saw go down
//! changes nothing, and a card picked up with Confirm stays picked up, so the player can
//! finish with the keyboard or the mouse.

use app_client::Input;
use kit_ui::input::{
    Input as DeviceInput, KeyPhase, Lifecycle, Nav, NavPhase, PadButton, PadDirection, PadEvent,
    PadMove, PadStick,
};
use vellum_protocol::prompt::Click;
use vellum_protocol::script::Subject;

use super::flat_layer::{client, deciding, prompt};
use super::full_control_hold::{control, full_control, sent, trigger};
use super::pickup::{MS, SETTLED, at_scry, clicks, focus, held, nav};

fn disconnected() -> Input {
    Input::Device(DeviceInput::Pad(PadEvent::Disconnected))
}

fn focus_lost() -> Input {
    Input::Device(DeviceInput::Lifecycle(Lifecycle::Focused(false)))
}

#[test]
fn a_disconnect_releases_the_held_trigger_and_its_late_up_is_ignored() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    let _ = sent(&mut client);

    client.handle(trigger(true));
    assert_eq!(full_control(&sent(&mut client).0), [true]);
    // Older hosts send the synthetic up first, then the disconnect itself.
    client.handle(trigger(false));
    client.handle(disconnected());
    let (stops, saved) = sent(&mut client);
    assert_eq!(full_control(&stops), [false], "the hold is released once");
    assert!(!saved, "releasing the hold saves nothing");
    assert!(!client.full_control_held());

    // After a reconnect, an up for the trigger that was released changes nothing.
    client.handle(trigger(false));
    assert_eq!(sent(&mut client), (Vec::new(), false));
    assert!(!client.full_control_held());
}

#[test]
fn losing_focus_releases_the_held_key_and_button_even_without_their_ups() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    let _ = sent(&mut client);

    client.handle(control(KeyPhase::Down));
    assert_eq!(full_control(&sent(&mut client).0), [true]);
    client.handle(focus_lost());
    assert_eq!(full_control(&sent(&mut client).0), [false]);
    assert!(!client.full_control_held());

    // Control's up, arriving once the window has focus again, is stray.
    client.handle(control(KeyPhase::Up));
    assert_eq!(sent(&mut client), (Vec::new(), false));

    // A held controller button is released the same way on focus loss.
    client.handle(trigger(true));
    assert_eq!(full_control(&sent(&mut client).0), [true]);
    client.handle(focus_lost());
    assert_eq!(full_control(&sent(&mut client).0), [false]);
    assert!(!client.full_control_held());

    // Its late up after focus returns is ignored.
    client.handle(trigger(false));
    assert_eq!(sent(&mut client), (Vec::new(), false));
}

#[test]
fn stray_ups_change_nothing() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    let _ = sent(&mut client);

    client.handle(control(KeyPhase::Up));
    client.handle(trigger(false));
    client.handle(Input::Device(DeviceInput::Pad(PadEvent::Up(
        PadButton::South,
    ))));
    client.handle(Input::Device(DeviceInput::Pad(PadEvent::Move(PadMove {
        stick: PadStick::DPad,
        direction: PadDirection::Right,
        phase: NavPhase::Up,
    }))));
    assert_eq!(sent(&mut client), (Vec::new(), false));
    assert!(!client.full_control_held());
}

#[test]
fn a_picked_up_card_stays_picked_up_and_confirm_still_drops_it() {
    let (mut client, island) = at_scry();
    focus(&mut client, island);
    nav(&mut client, Nav::Confirm);
    assert!(held(&mut client, SETTLED + 2 * MS, island));

    client.handle(disconnected());
    client.handle(focus_lost());
    assert!(
        held(&mut client, SETTLED + 3 * MS, island),
        "neither event puts the Island back"
    );
    assert_eq!(clicks(&mut client), [], "neither event sends anything");

    nav(&mut client, Nav::Right);
    nav(&mut client, Nav::Confirm);
    client.frame(SETTLED + 4 * MS);
    let expected = Click::Drop {
        on: Subject::Object { slot: island },
        pile: 1,
        at: 2,
    };
    assert_eq!(
        clicks(&mut client),
        [expected],
        "Confirm drops it at the end of Top"
    );
    assert!(!held(&mut client, SETTLED + 5 * MS, island));
}
